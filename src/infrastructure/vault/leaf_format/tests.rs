//! Unit tests of the leaf codec as a whole: `write_leaf` and `parse_leaf`
//! on hand-built leaves and files.

/// #454: a block that opens with a link whose label looks like block syntax.
/// After `> `, `[!…` is the header of an Obsidian callout: `> [!](…)` read
/// back raw. Quotes, callouts, every list kind and the paragraph, nested in
/// a quote too.
#[test]
fn blocks_that_open_with_a_callout_like_link_round_trip() {
    let labels = [
        "!", "!note", "!x|y", "!verse", "!tip] x", "!note]-", "!💡", " ", "x", "X", "/", "^1",
        "[x]", "] ", "]\t", "]", "] x", "x] ", "\\] ",
    ];
    let urls = [
        format!("pinkha://leaf/{}", Uuid::from_u128(0x4444)),
        "https://example.org".to_string(),
    ];
    let mut failures = Vec::new();
    for label in labels {
        for url in &urls {
            let runs = vec![InlineText {
                content: label.into(),
                styles: vec![InlineStyle::Link(url.clone())],
            }];
            let mut nested = Block::new(BlockContent::Quote {
                icon: None,
                text: text("outer"),
            });
            nested.children.push(Block::new(BlockContent::Quote {
                icon: None,
                text: runs.clone(),
            }));
            let mut leaf = Leaf::new(vec![]);
            leaf.id = Uuid::from_u128(11);
            leaf.add_block(BlockContent::Quote {
                icon: None,
                text: runs.clone(),
            });
            leaf.add_block(BlockContent::Quote {
                icon: Some("💡".into()),
                text: runs.clone(),
            });
            leaf.add_block(BlockContent::BulletedListItem(runs.clone()));
            leaf.add_block(BlockContent::Todo {
                text: runs.clone(),
                done: true,
            });
            leaf.add_block(BlockContent::NumberedListItem(runs.clone()));
            leaf.add_block(BlockContent::Text(runs.clone()));
            leaf.blocks.push(nested);
            let links = LinkTable::default();
            let written = write(&leaf, "Sans titre", &links, None);
            let parsed = parse(&written, "Sans titre", &links);
            if let Some(difference) =
                equivalence::leaf_difference(&leaf, &parsed.leaf, &Default::default())
            {
                failures.push(format!("[{label:?}]({url}): {difference}"));
            } else if write(&parsed.leaf, "Sans titre", &links, None) != written {
                failures.push(format!("[{label:?}]({url}): not a fixed point"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// #429: a link label that starts like a syntax (`#a1`, a tag) after a
/// letter. The writer judged the `#` by the letter before it, the reader by
/// the `[` it actually follows — and read a tag. Every character that opens
/// something at the start of a label, in the title and in the body.
#[test]
fn link_labels_that_start_like_a_syntax_round_trip() {
    let known = Uuid::from_u128(0x1111);
    let mut links = LinkTable::default();
    links.leaves.insert(
        known,
        LinkTarget {
            path: "Pain".into(),
            title: "Pain".into(),
            is_subpage: false,
        },
    );
    let urls = [
        format!("pinkha://leaf/{known}"),
        format!("pinkha://leaf/{}", Uuid::from_u128(0x4444)),
        "https://example.org".to_string(),
    ];
    let starts = [
        "#a1", "#mot ", "^abc", "^[x]", "!x", "![[y]]", "[x]", "|x", "==x==", "%%x%%", "$x$",
        "&amp;", "*x*", "_x_", "~~x~~", "`x`", "<u>", "-x", "+x", "1. x", "> x", "[[Pain]]",
        "[^1]",
    ];
    for before in ["", "mot", "mot ", "**"] {
        for start in starts {
            for url in &urls {
                let runs = vec![
                    InlineText {
                        content: before.into(),
                        styles: vec![],
                    },
                    InlineText {
                        content: start.into(),
                        styles: vec![InlineStyle::Link(url.clone())],
                    },
                ];
                let mut leaf = Leaf::new(runs.clone());
                leaf.id = Uuid::from_u128(10);
                leaf.add_block(BlockContent::Text(runs.clone()));
                leaf.add_block(BlockContent::NumberedListItem(runs.clone()));
                leaf.add_block(BlockContent::Heading {
                    text: runs.clone(),
                    level: 2,
                });
                // The file name the store would give this title.
                let stem = crate::infrastructure::vault::file_name::file_stem_for_title(&format!(
                    "{before}{start}"
                ));
                let written = write(&leaf, &stem, &links, None);
                let parsed = parse(&written, &stem, &links);
                assert_eq!(
                    equivalence::leaf_difference(&leaf, &parsed.leaf, &Default::default()),
                    None,
                    "{before:?} + [{start:?}]({url})\n{written}"
                );
                assert_eq!(write(&parsed.leaf, &stem, &links, None), written);
            }
        }
    }
}

use std::collections::HashMap;

use chrono::FixedOffset;
use uuid::Uuid;

use super::*;
use crate::domain::book::{Book, Property, PropertyType, PropertyValue};
use crate::domain::callout::CalloutFold;
use crate::domain::leaf::{InlineStyle, InlineText};
use crate::infrastructure::vault::book_format::{
    NoRelationLinks, read_row, row_frontmatter, row_keys,
};

fn paris() -> FixedOffset {
    FixedOffset::east_opt(3600).unwrap_or(FixedOffset::east_opt(0).expect("utc"))
}

fn text(s: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: s.into(),
        styles: vec![],
    }]
}

fn parse(source: &str, stem: &str, links: &LinkTable) -> ParsedLeaf {
    let zone = paris();
    let ctx = ParseContext {
        file_stem: stem,
        relative_path: &format!("{stem}.md"),
        zone: &zone,
        links,
        shelf_id: None,
        parent_leaf_id: None,
    };
    parse_leaf(source, &ctx).expect("reads")
}

fn write(leaf: &Leaf, stem: &str, links: &LinkTable, previous: Option<&ParsedLeaf>) -> String {
    let zone = paris();
    let refs = previous.map(|p| p.block_refs.clone()).unwrap_or_default();
    let ctx = WriteContext {
        file_stem: stem,
        zone: &zone,
        links,
        block_refs: &refs,
        previous: previous.map(|p| &p.source),
        deleted_at: previous.and_then(|p| p.deleted_at.as_deref()),
        row: None,
    };
    write_leaf(leaf, &ctx)
}

#[test]
fn a_new_leaf_is_written_in_canonical_form() {
    let mut leaf = Leaf::new(text("Journal"));
    leaf.id = Uuid::from_u128(1);
    leaf.created_at = Some("2026-12-16T08:30:00+00:00".into());
    leaf.add_block(BlockContent::Text(text("Bonjour.")));
    leaf.add_block(BlockContent::BulletedListItem(text("un")));
    leaf.add_block(BlockContent::BulletedListItem(text("deux")));
    leaf.add_block(BlockContent::NumberedListItem(text("premier")));
    leaf.add_block(BlockContent::NumberedListItem(text("second")));
    assert_eq!(
        write(&leaf, "Journal", &LinkTable::default(), None),
        "---\nid: 00000000-0000-0000-0000-000000000001\ncreated: 2026-12-16T09:30\n\
         pinkha_created: 2026-12-16T09:30:00+01:00\n---\n\nBonjour.\n\n- un\n- deux\n\n\
         1. premier\n2. second\n"
    );
}

#[test]
fn an_edited_paragraph_is_the_only_change() {
    let source = "---\nid: 00000000-0000-0000-0000-000000000002\ntags:\n  - a   \n---\n\n\
                  * a list Obsidian wrote\n* with stars\n\n\n| t | a |\n|---|---|\n\nOld text.\n\n\nTail.";
    let parsed = parse(source, "Note", &LinkTable::default());
    let mut leaf = parsed.leaf.clone();
    let index = leaf
        .blocks
        .iter()
        .position(|b| matches!(&b.content, BlockContent::Text(t) if t[0].content == "Old text."))
        .expect("the paragraph");
    leaf.blocks[index].content = BlockContent::Text(text("New text."));
    let written = write(&leaf, "Note", &LinkTable::default(), Some(&parsed));
    assert_eq!(written, source.replace("Old text.", "New text."));
}

#[test]
fn a_removed_block_takes_its_separator_and_a_new_one_gets_the_canonical_one() {
    let source = "---\nid: 00000000-0000-0000-0000-000000000003\n---\n\nA.\n\n\nB.\n\nC.\n";
    let parsed = parse(source, "N", &LinkTable::default());
    let mut leaf = parsed.leaf.clone();
    leaf.blocks.remove(1);
    leaf.add_block(BlockContent::Divider);
    let written = write(&leaf, "N", &LinkTable::default(), Some(&parsed));
    assert_eq!(
        written,
        "---\nid: 00000000-0000-0000-0000-000000000003\n---\n\nA.\n\nC.\n\n---\n"
    );
}

#[test]
fn block_references_are_kept_and_placed_as_obsidian_does() {
    let source = "---\nid: 00000000-0000-0000-0000-000000000004\n---\n\nPara ^p1\n\n\
                  - item ^i1\n\n> quoted\n\n^q1\n";
    let parsed = parse(source, "N", &LinkTable::default());
    let mut refs: Vec<&str> = parsed.block_refs.values().map(String::as_str).collect();
    refs.sort_unstable();
    assert_eq!(refs, vec!["i1", "p1", "q1"]);
    let leaf_id = parsed.leaf.id;
    assert_eq!(
        parsed.leaf.blocks[0].id,
        block_id_for_reference(leaf_id, "p1")
    );
    assert_eq!(
        parsed.leaf.blocks[2].id,
        block_id_for_reference(leaf_id, "q1")
    );
    let mut fresh = parsed.clone();
    fresh.source.text.clear();
    let zone = paris();
    let ctx = WriteContext {
        file_stem: "N",
        zone: &zone,
        links: &LinkTable::default(),
        block_refs: &parsed.block_refs,
        previous: None,
        deleted_at: None,
        row: None,
    };
    assert_eq!(write_leaf(&parsed.leaf, &ctx), source);
}

#[test]
fn reading_a_note_without_frontmatter_writes_nothing_until_it_changes() {
    let source = "Just a line from Obsidian.";
    let parsed = parse(source, "Plain", &LinkTable::default());
    assert!(!parsed.has_stored_id);
    assert_eq!(parsed.leaf.id, provisional_leaf_id("Plain.md"));
    assert_eq!(
        write(&parsed.leaf, "Plain", &LinkTable::default(), Some(&parsed)),
        source
    );
    let mut leaf = parsed.leaf.clone();
    leaf.locked = true;
    assert_eq!(
        write(&leaf, "Plain", &LinkTable::default(), Some(&parsed)),
        format!(
            "---\nid: {}\npinkha_locked: true\n---\n\nJust a line from Obsidian.",
            parsed.leaf.id
        )
    );
}

#[test]
fn a_title_renamed_in_obsidian_gives_way_to_the_file_name() {
    let source = "---\nid: 00000000-0000-0000-0000-000000000005\ntitle: \"Old: **name**\"\n---\n";
    let agreeing = parse(source, "Old- name", &LinkTable::default());
    assert!(!agreeing.edited_outside);
    assert!(
        agreeing
            .leaf
            .title
            .iter()
            .any(|r| r.styles == vec![InlineStyle::Bold])
    );
    let renamed = parse(source, "New name", &LinkTable::default());
    assert!(renamed.edited_outside);
    assert_eq!(renamed.leaf.title, text("New name"));
    let written = write(
        &renamed.leaf,
        "New name",
        &LinkTable::default(),
        Some(&renamed),
    );
    assert_eq!(
        written,
        "---\nid: 00000000-0000-0000-0000-000000000005\n---\n"
    );
}

#[test]
fn a_wall_clock_edited_in_obsidian_wins_and_both_keys_are_rewritten() {
    let source = "---\nid: 00000000-0000-0000-0000-000000000006\ncreated: 2026-12-16T11:00\n\
                  pinkha_created: 2026-12-16T09:30:00+01:00\n---\n";
    let parsed = parse(source, "N", &LinkTable::default());
    assert!(parsed.edited_outside);
    assert_eq!(
        parsed.leaf.created_at.as_deref(),
        Some("2026-12-16T11:00:00+01:00")
    );
    let written = write(&parsed.leaf, "N", &LinkTable::default(), Some(&parsed));
    assert_eq!(
        written,
        "---\nid: 00000000-0000-0000-0000-000000000006\ncreated: 2026-12-16T11:00\n\
         pinkha_created: 2026-12-16T11:00:00+01:00\n---\n"
    );
}

#[test]
fn invalid_frontmatter_is_a_typed_error() {
    let zone = paris();
    let links = LinkTable::default();
    let ctx = ParseContext {
        file_stem: "N",
        relative_path: "N.md",
        zone: &zone,
        links: &links,
        shelf_id: None,
        parent_leaf_id: None,
    };
    assert!(matches!(
        parse_leaf("---\nkey: [unclosed\n---\n", &ctx),
        Err(VaultFormatError::InvalidYaml(_))
    ));
    assert!(matches!(
        parse_leaf("---\n- a list\n---\n", &ctx),
        Err(VaultFormatError::InvalidValue { .. })
    ));
}

#[test]
fn a_json_frontmatter_is_rewritten_whole_when_it_changes() {
    let source = "---\n{\"id\": \"00000000-0000-0000-0000-000000000007\", \"tags\": [\"x\"]}\n---\n\nBody.\n";
    let parsed = parse(source, "N", &LinkTable::default());
    assert_eq!(parsed.leaf.id, Uuid::from_u128(7));
    assert_eq!(
        write(&parsed.leaf, "N", &LinkTable::default(), Some(&parsed)),
        source
    );
    let mut leaf = parsed.leaf.clone();
    leaf.locked = true;
    assert_eq!(
        write(&leaf, "N", &LinkTable::default(), Some(&parsed)),
        "---\nid: 00000000-0000-0000-0000-000000000007\npinkha_locked: true\ntags:\n  - x\n---\n\nBody.\n"
    );
}

#[test]
fn row_values_are_written_and_read_with_the_book_codec() {
    let status = Property::new("Statut", PropertyType::Selection(vec![]));
    let pages = Property::new("Pages", PropertyType::Number);
    let book = Book::new(
        text("Lectures"),
        vec![
            Property::new("Titre", PropertyType::Title),
            status.clone(),
            pages.clone(),
        ],
    );
    let mut values = HashMap::new();
    values.insert(status.id, PropertyValue::Selection(Some("Lu".into())));
    values.insert(pages.id, PropertyValue::Number(412.0));
    let entries = row_frontmatter(&book, &values, &NoRelationLinks);
    let keys = row_keys(&book);
    let mut leaf = Leaf::new(text("Dune"));
    leaf.id = Uuid::from_u128(8);
    let zone = paris();
    let links = LinkTable::default();
    let empty = HashMap::new();
    fn ctx<'a>(
        zone: &'a FixedOffset,
        links: &'a LinkTable,
        refs: &'a HashMap<Uuid, String>,
        keys: &'a [String],
        previous: Option<&'a LeafSource>,
        entries: &'a [(String, FrontmatterValue)],
    ) -> WriteContext<'a> {
        WriteContext {
            file_stem: "Dune",
            zone,
            links,
            block_refs: refs,
            previous,
            deleted_at: None,
            row: Some(RowFrontmatter { keys, entries }),
        }
    }
    let ctx = |previous, entries| ctx(&zone, &links, &empty, &keys, previous, entries);
    let written = write_leaf(&leaf, &ctx(None, &entries));
    assert_eq!(
        written,
        "---\nid: 00000000-0000-0000-0000-000000000008\nStatut: Lu\nPages: 412\n---\n"
    );
    let parsed = parse(&written, "Dune", &links);
    let row = read_row(
        &book,
        &parsed.frontmatter,
        &parsed.leaf.title,
        &NoRelationLinks,
        &zone,
    );
    assert_eq!(
        row.values.get(&pages.id),
        Some(&PropertyValue::Number(412.0))
    );
    // Unchanged: the file is given back. An emptied cell loses its key.
    assert_eq!(
        write_leaf(&parsed.leaf, &ctx(Some(&parsed.source), &entries)),
        written
    );
    values.remove(&status.id);
    let fewer = row_frontmatter(&book, &values, &NoRelationLinks);
    assert_eq!(
        write_leaf(&parsed.leaf, &ctx(Some(&parsed.source), &fewer)),
        "---\nid: 00000000-0000-0000-0000-000000000008\nPages: 412\n---\n"
    );

    // A row written in the older always-double-quoted style: its values are
    // unchanged, so its lines are given back as they are, quotes included.
    // Only a key whose value changes is written again, in the new form.
    let old_style =
        "---\nid: 00000000-0000-0000-0000-000000000008\nStatut: \"Lu\"\nPages: 412\n---\n";
    let parsed = parse(old_style, "Dune", &links);
    let mut leaf = parsed.leaf.clone();
    assert_eq!(
        write_leaf(&leaf, &ctx(Some(&parsed.source), &entries)),
        old_style
    );
    leaf.locked = true;
    assert_eq!(
        write_leaf(&leaf, &ctx(Some(&parsed.source), &entries)),
        "---\nid: 00000000-0000-0000-0000-000000000008\npinkha_locked: true\nStatut: \"Lu\"\nPages: 412\n---\n"
    );
    values.insert(pages.id, PropertyValue::Number(413.0));
    values.insert(status.id, PropertyValue::Selection(Some("À lire".into())));
    let changed = row_frontmatter(&book, &values, &NoRelationLinks);
    assert_eq!(
        write_leaf(&parsed.leaf, &ctx(Some(&parsed.source), &changed)),
        "---\nid: 00000000-0000-0000-0000-000000000008\nStatut: À lire\nPages: 413\n---\n"
    );
}

#[test]
fn leaf_inline_markdown_serves_the_book_codec() {
    let inline = LeafInline {
        links: &LinkTable::default(),
    };
    let runs = vec![
        InlineText {
            content: "Mes ".into(),
            styles: vec![],
        },
        InlineText {
            content: "lectures".into(),
            styles: vec![InlineStyle::Bold],
        },
        InlineText {
            content: "\nà venir".into(),
            styles: vec![],
        },
    ];
    let markdown = inline.markdown_of(&runs);
    assert_eq!(markdown, "Mes **lectures**<br>à venir");
    assert_eq!(inline.runs_of(&markdown), runs);
}

#[test]
fn markers_for_targets_the_vault_does_not_have() {
    let mut leaf = Leaf::new(text("N"));
    leaf.id = Uuid::from_u128(9);
    let missing = Uuid::from_u128(77);
    leaf.add_block(BlockContent::Leaf { id: missing });
    leaf.add_block(BlockContent::Book { id: missing });
    leaf.add_block(BlockContent::Embed {
        url: "not a url".into(),
    });
    let links = LinkTable::default();
    let written = write(&leaf, "N", &links, None);
    assert!(written.contains("<!-- pinkha:leaf id=\"00000000-0000-0000-0000-00000000004d\" -->"));
    assert!(written.contains("<!-- pinkha:book id=\"00000000-0000-0000-0000-00000000004d\" -->"));
    assert!(written.contains("<!-- pinkha:embed url=\"not a url\" -->"));
    let parsed = parse(&written, "N", &links);
    assert_eq!(
        equivalence::leaf_difference(&leaf, &parsed.leaf, &Default::default()),
        None
    );
}

#[test]
fn unknown_markers_and_odd_forms_stay_raw() {
    let source = "<!-- pinkha:future x=\"1\" -->\n\n<!-- pinkha:leaf id=\"bad\" -->\n\n\
                  <!-- a comment\nover lines -->\n";
    let parsed = parse(source, "N", &LinkTable::default());
    assert!(
        parsed
            .leaf
            .blocks
            .iter()
            .all(|b| matches!(b.content, BlockContent::Raw { .. }))
    );
    assert_eq!(parsed.leaf.blocks.len(), 3);
    assert_eq!(
        write(&parsed.leaf, "N", &LinkTable::default(), Some(&parsed)),
        source
    );
}

/// The other spellings of a heading and of code are read as what they are,
/// and kept as typed until the block changes.
#[test]
fn every_spelling_of_a_heading_and_of_code_is_understood() {
    let code = |text: &str| BlockContent::Code {
        language: String::new(),
        text: text.into(),
    };
    for (source, written) in [
        ("Title\nof two lines\n===", "# Title<br>of two lines"),
        ("Title\n---", "## Title"),
        ("    indented\n\n      code", "```\nindented\n\n  code\n```"),
        ("```\nnever closed", "```\nnever closed\n```"),
        ("  ```\n  a\n    b\n  ```", "```\na\n  b\n```"),
    ] {
        let blocks = read_fragment(source);
        assert_eq!(blocks.len(), 1, "{source:?}");
        assert_eq!(write_fragment(&blocks), written, "{source:?}");
    }
    assert_eq!(read_fragment("    a")[0].content, code("a"));
}

/// What a sub-list needs is to stand past its parent's marker: two columns
/// for a bullet, three for `1.`, a tab for both.
#[test]
fn sub_lists_are_found_at_every_indentation() {
    let outline = |source: &str| {
        fn walk(blocks: &[Block]) -> String {
            blocks
                .iter()
                .map(|b| {
                    let text: String = b
                        .content
                        .rich_texts()
                        .into_iter()
                        .flatten()
                        .map(|run| run.content.as_str())
                        .collect();
                    match walk(&b.children) {
                        inner if inner.is_empty() => text,
                        inner => format!("{text}[{inner}]"),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        }
        walk(&read_fragment(source))
    };
    for indent in ["  ", "   ", "    ", "\t"] {
        assert_eq!(outline(&format!("- a\n{indent}- b\n- c")), "a[b] c");
    }
    assert_eq!(outline("- a\n - b"), "a b", "one column is not enough");
    assert_eq!(outline("1. a\n   - b\n2. c"), "a[b] c");
    assert_eq!(outline("- a\n  - b\n    - c\n      - d"), "a[b[c[d]]]");
    assert_eq!(outline("- a\n\n  more\n- b"), "a[more] b");
    assert_eq!(outline("- a\nlazy\n- b"), "a\nlazy b");
    assert_eq!(outline("- > quoted"), "[quoted]");
    assert_eq!(
        outline("- a\n\t-\n\t2. b"),
        "a[ b]",
        "as Pinkha writes them"
    );
}

#[test]
fn a_list_keeps_its_first_number_and_its_marks() {
    let numbers = |source: &str| -> Vec<Option<u32>> {
        read_fragment(source).iter().map(|b| b.list_start).collect()
    };
    assert_eq!(numbers("1. a\n2. b"), [None, None]);
    assert_eq!(numbers("5. a\n9. b"), [Some(5), None]);
    assert_eq!(numbers("1. a\n2) b\n3) c"), [None, Some(2), None]);
    assert_eq!(numbers("text\n\n0. a"), [None, Some(0)]);
    let rewritten = |source: &str| write_fragment(&read_fragment(source));
    assert_eq!(rewritten("5. a\n9. b"), "5. a\n6. b");
    assert_eq!(rewritten("1. a\n2) b"), "1. a\n2) b");

    // One item changes: the others keep `*` and `1)`, so it takes them too.
    for source in ["* a\n* b\n", "1) a\n2) b\n"] {
        let mut parsed = parse(source, "N", &LinkTable::default());
        for run in parsed.leaf.blocks[0].content.rich_texts_mut() {
            run[0].content = "z".into();
        }
        let written = write(&parsed.leaf, "N", &LinkTable::default(), Some(&parsed));
        assert!(
            written.ends_with(&source.replacen('a', "z", 1)),
            "{written:?}"
        );
    }
}

#[test]
fn a_footnote_is_its_marks_and_its_note() {
    let source =
        "One[^a] two[^2].\n\n[^a]: The *first*.\n[^2]: The second.\n\n\tIts second paragraph.";
    let blocks = read_fragment(source);
    assert_eq!(blocks.len(), 3);
    assert_eq!(
        blocks[0].content.rich_texts()[0][1].styles,
        [InlineStyle::Footnote("a".into())]
    );
    assert!(matches!(&blocks[2].content, BlockContent::Footnote { label, .. } if label == "2"));
    assert_eq!(blocks[2].children.len(), 1);
    assert_eq!(write_fragment(&blocks), source);

    assert_eq!(
        crate::domain::leaf::footnote_labels(&blocks),
        ["a", "2"],
        "in the order of the marks"
    );
    assert_eq!(crate::domain::leaf::free_footnote_label(&blocks), "1");
    // Not notes: a link whose text starts with a caret, a label with a blank.
    for source in ["[^x](https://e.org)", "[^two words]", "[^]"] {
        assert!(
            !read_fragment(source)[0].content.rich_texts()[0]
                .iter()
                .any(|run| matches!(run.styles[..], [InlineStyle::Footnote(_)])),
            "{source}"
        );
    }
}

#[test]
fn a_quote_holds_any_block() {
    for source in [
        "> - a\n> - b",
        "> # T\n>\n> x",
        "> > deep",
        "> ```\n> code\n> ```",
        "> 3. c",
        "> text\n>\n> - a",
        "> [!note] 💡\n> - [ ] a",
    ] {
        let blocks = read_fragment(source);
        assert!(
            matches!(blocks[0].content, BlockContent::Quote { .. }),
            "{source:?}"
        );
        assert!(!blocks[0].children.is_empty(), "{source:?}");
        assert_eq!(write_fragment(&blocks), source);
    }
}

/// A skin-toned icon is a longer string, not a new kind of icon: one person
/// (base + modifier), two people (a ZWJ sequence with a modifier on each
/// person) and a gendered one (modifier, ZWJ, sign, VS16). Each must leave
/// the frontmatter and a callout header exactly as it went in.
#[test]
fn skin_toned_icons_round_trip_through_the_vault() {
    let icons = [
        "\u{1F44B}\u{1F3FD}",
        "\u{1F9D1}\u{1F3FD}\u{200D}\u{1F91D}\u{200D}\u{1F9D1}\u{1F3FD}",
        "\u{1F64B}\u{1F3FF}\u{200D}\u{2640}\u{FE0F}",
    ];
    for icon in icons {
        let mut leaf = Leaf::new(text("Équipe"));
        leaf.id = Uuid::from_u128(0x70);
        leaf.icon = Some(icon.into());
        leaf.add_block(BlockContent::Quote {
            icon: Some(icon.into()),
            text: text("Bienvenue"),
        });
        let links = LinkTable::default();
        let written = write(&leaf, "Équipe", &links, None);
        let parsed = parse(&written, "Équipe", &links);
        assert_eq!(
            parsed.leaf.icon.as_deref(),
            Some(icon),
            "frontmatter: {written}"
        );
        assert!(
            matches!(&parsed.leaf.blocks[0].content,
                     BlockContent::Quote { icon: Some(i), .. } if i == icon),
            "callout header: {written}"
        );
        assert_eq!(
            write(&parsed.leaf, "Équipe", &links, Some(&parsed)),
            written
        );
    }
}

#[test]
fn a_reference_link_leads_where_its_definition_says() {
    let source =
        "See [the site][Ref] and [ref].\n\n[ref]: https://a.org \"Title\"\n[ref]: https://b.org";
    let blocks = read_fragment(source);
    assert_eq!(blocks.len(), 2, "the definitions are one raw block");
    assert_eq!(
        blocks[0].content.rich_texts()[0][1],
        InlineText {
            content: "the site".into(),
            styles: vec![
                InlineStyle::Link("https://a.org".into()),
                InlineStyle::Title("Title".into()),
            ],
        }
    );
    // Without its definition, it is text.
    assert_eq!(
        write_fragment(&read_fragment("See [the site][ref].")),
        "See \\[the site\\]\\[ref\\]."
    );
}

/// Emphasis against a letter opens nothing in Markdown when it starts with a
/// punctuation mark: it is spelt as a tag, there and nowhere else.
#[test]
fn emphasis_is_a_tag_only_where_stars_would_not_be_read() {
    let run = |content: &str, styles: &[InlineStyle]| InlineText {
        content: content.into(),
        styles: styles.to_vec(),
    };
    for (runs, written) in [
        (
            vec![
                run("a", &[]),
                run("(b)", &[InlineStyle::Bold]),
                run("c", &[]),
            ],
            "a<strong>(b)</strong>c",
        ),
        (
            vec![
                run("a ", &[]),
                run("(b)", &[InlineStyle::Bold]),
                run(" c", &[]),
            ],
            "a **(b)** c",
        ),
        (
            vec![
                run("\"x\"", &[InlineStyle::Italic]),
                run("s, ", &[]),
                run("y", &[InlineStyle::Italic]),
            ],
            "<em>\"x\"</em>s, *y*",
        ),
        (
            vec![
                run("sha", &[]),
                run("לֹ", &[InlineStyle::Bold]),
                run("m", &[]),
            ],
            "sha**לֹ**m",
        ),
    ] {
        let block = Block::new(BlockContent::Text(runs));
        let text = write_fragment(std::slice::from_ref(&block));
        assert_eq!(text, written);
        assert!(equivalence::inline_equivalent(
            block.content.rich_texts()[0],
            read_fragment(&text)[0].content.rich_texts()[0],
        ));
    }
}

#[test]
fn an_address_is_a_link_and_stays_bare() {
    let source = "See https://a.org/x_y, www.b.org and me@c.org.";
    let blocks = read_fragment(source);
    let links: Vec<_> = blocks[0].content.rich_texts()[0]
        .iter()
        .flat_map(|run| &run.styles)
        .collect();
    assert_eq!(
        links,
        [
            &InlineStyle::Link("https://a.org/x_y".into()),
            &InlineStyle::Link("http://www.b.org".into()),
            &InlineStyle::Link("mailto:me@c.org".into()),
        ]
    );
    assert_eq!(write_fragment(&blocks), source);
}

#[test]
fn a_mail_address_in_brackets_is_a_link() {
    let blocks = read_fragment("To <me+x@c.org>, please.");
    let runs = blocks[0].content.rich_texts()[0];
    assert_eq!(runs[1].content, "me+x@c.org");
    assert_eq!(
        runs[1].styles,
        [InlineStyle::Link("mailto:me+x@c.org".into())]
    );
}

#[test]
fn a_highlight_has_the_colours_of_obsidian() {
    let band = |content: &str, name: &str| InlineText {
        content: content.into(),
        styles: vec![InlineStyle::Highlight(name.into())],
    };
    for (source, runs) in [
        ("==text==", vec![band("text", "")]),
        ("==🔴Important==", vec![band("Important", "red")]),
        (
            "==&#128308; is a circle==",
            vec![band("🔴 is a circle", "")],
        ),
    ] {
        let blocks = read_fragment(source);
        assert_eq!(blocks[0].content, BlockContent::Text(runs), "{source}");
        assert_eq!(write_fragment(&blocks), source);
    }
    for source in ["a == b == c", "a ==b", "\\=\\=b\\=\\="] {
        let blocks = read_fragment(source);
        assert!(
            blocks[0].content.rich_texts()[0]
                .iter()
                .all(|run| run.styles.is_empty()),
            "{source}"
        );
    }
    let bold = read_fragment("==a **b** c==");
    assert_eq!(bold[0].content.rich_texts()[0].len(), 3);
    assert_eq!(write_fragment(&bold), "==a **b** c==");
}

#[test]
fn a_callout_has_a_type_a_title_and_blocks() {
    let source =
        "> [!warning]- Read **this**\n> A first line.\n> - item\n>\n> > [!faq]\n> > Inside.";
    let blocks = read_fragment(source);
    let BlockContent::Callout { kind, title, fold } = &blocks[0].content else {
        panic!("a callout: {:?}", blocks[0].content);
    };
    assert_eq!(
        (kind.as_str(), title.len(), *fold),
        ("warning", 2, CalloutFold::Closed)
    );
    assert_eq!(blocks[0].children.len(), 3);
    assert!(
        matches!(&blocks[0].children[2].content, BlockContent::Callout { kind, .. } if kind == "faq")
    );
    let written = write_fragment(&blocks);
    assert_eq!(
        written,
        "> [!warning]- Read **this**\n> A first line.\n>\n> - item\n>\n> > [!faq]\n> > Inside."
    );
    // Pinkha's own stays what it is, and a title that looks like it is a title.
    assert!(matches!(
        &read_fragment("> [!note] 💡\n> Text")[0].content,
        BlockContent::Quote { icon: Some(icon), .. } if icon == "💡"
    ));
    assert!(matches!(
        read_fragment("> [!NOTE] 💡\n> Text")[0].content,
        BlockContent::Callout { .. }
    ));
}

#[test]
fn a_formula_has_its_lines_or_a_line_of_its_own() {
    let tex_of = |source: &str| match &read_fragment(source)[0].content {
        BlockContent::Math { tex } => tex.clone(),
        other => panic!("{source}: {other:?}"),
    };
    let source = "$$\n\\begin{vmatrix}a & b\\\\\n\nc & d\n\\end{vmatrix}\n$$";
    assert_eq!(write_fragment(&read_fragment(source)), source);
    assert_eq!(tex_of("$$x^2$$"), "x^2");
    assert_eq!(tex_of("$$ a\nb $$"), "a\nb");
    assert_eq!(tex_of("$$\n$$"), "");
    let inside = read_fragment("Text\n$$x$$\nmore\n- $$y$$\n> $$\n> z\n> $$");
    assert_eq!(inside.len(), 5, "{inside:?}");
    for (at, tex) in [(3, "y"), (4, "z")] {
        assert_eq!(
            inside[at].children[0].content,
            BlockContent::Math { tex: tex.into() }
        );
    }
    // A text goes on after it, or nothing ends it: a paragraph.
    for source in ["$$x$$ is a square", "$$ never closed\n\nNext"] {
        assert!(matches!(
            read_fragment(source)[0].content,
            BlockContent::Text(_)
        ));
    }
}

#[test]
fn a_formula_in_a_cell_keeps_its_bars() {
    let source = "| Norm |\n| --- |\n| $\\Vert x\\|$ |";
    let BlockContent::Table(table) = &read_fragment(source)[0].content else {
        panic!("a table");
    };
    let cell = &table.rows()[1][0][0];
    assert_eq!(cell.content, "\\Vert x|");
    assert_eq!(cell.styles, [InlineStyle::Math]);
    assert_eq!(write_fragment(&read_fragment(source)), source);
}

#[test]
fn a_comment_has_its_lines_or_its_place_in_a_text() {
    let source = "Text %%here%% goes on.\n\n%%\n# Not a title\n\n- [ ] nor a task\n%%\n\nAfter";
    let blocks = read_fragment(source);
    assert_eq!(write_fragment(&blocks), source);
    assert_eq!(blocks.len(), 3, "{blocks:?}");
    assert_eq!(
        blocks[1].content,
        BlockContent::Comment {
            text: "# Not a title\n\n- [ ] nor a task".into()
        }
    );
    let BlockContent::Text(runs) = &blocks[0].content else {
        panic!("a text");
    };
    assert_eq!(runs[1].content, "here");
    assert_eq!(runs[1].styles, [InlineStyle::Comment]);

    let text_of = |source: &str| match &read_fragment(source)[0].content {
        BlockContent::Comment { text } => text.clone(),
        other => panic!("{source}: {other:?}"),
    };
    // Not the header of a table, which would show what is hidden.
    assert_eq!(text_of("%%\n- |\n%%"), "- |");
    assert_eq!(text_of("%% a\nb %%"), "a\nb");
    assert_eq!(text_of("%%\n%%"), "");
    assert_eq!(
        text_of("%% never closed\n\n# Hidden"),
        "never closed\n\n# Hidden"
    );

    // The second `%%` ends the comment of the line above it.
    let blocks = read_fragment("Text %%a\n%% on\n\nAfter");
    assert_eq!(blocks.len(), 2, "{blocks:?}");
    assert_eq!(read_fragment("Text\n%%\na\n%%\nAfter").len(), 3);
    assert_eq!(read_fragment("| a |\n| --- |\n%%\nsecret\n%%").len(), 2);
    for (at, source) in ["- %%\n  a\n  %%", "> %%\n> a\n> %%"].iter().enumerate() {
        let inside = &read_fragment(source)[0].children[0].content;
        assert_eq!(*inside, BlockContent::Comment { text: "a".into() }, "{at}");
    }
    let mut code = read_fragment("`%%a%%` and \\%%b\\%%");
    let BlockContent::Text(runs) = &mut code[0].content else {
        panic!("a text");
    };
    assert!(
        runs.iter()
            .all(|run| !run.styles.contains(&InlineStyle::Comment))
    );
}

#[test]
fn a_note_in_the_text_holds_text() {
    let source = "Word^[See [**here**](https://a.b), or \\[there\\].] and on.";
    let blocks = read_fragment(source);
    assert_eq!(write_fragment(&blocks), source);
    let BlockContent::Text(runs) = &blocks[0].content else {
        panic!("a text");
    };
    let note: String = runs
        .iter()
        .filter(|run| run.styles.contains(&InlineStyle::Note))
        .map(|run| run.content.as_str())
        .collect();
    assert_eq!(note, "See here, or [there].");
    let two = write_fragment(&read_fragment("a^[b]^[c]"));
    assert_eq!(two, "a^[b; c]");
    assert_eq!(write_fragment(&read_fragment("x^[]")), "x^\\[\\]");
    // `<b")]$>` would be a tag around the end of the note.
    let titled = vec![
        InlineText {
            content: "a".into(),
            styles: vec![
                InlineStyle::Note,
                InlineStyle::Link("https://a.b".into()),
                InlineStyle::Title("<b".into()),
            ],
        },
        InlineText {
            content: ">".into(),
            styles: vec![InlineStyle::Math],
        },
    ];
    let written = write_fragment(&[Block::new(BlockContent::Text(titled.clone()))]);
    assert_eq!(
        read_fragment(&written)[0].content,
        BlockContent::Text(titled)
    );
}

#[test]
fn a_task_keeps_what_is_in_its_box() {
    let source = "- [/] going\n- [-] dropped\n- [?] why\n- [x] done\n- [ ] to do\n- [🔥] now";
    let blocks = read_fragment(source);
    assert_eq!(write_fragment(&blocks), source);
    let states: String = blocks.iter().filter_map(Block::task_state).collect();
    assert_eq!(states, "/-?x 🔥");
    let done: Vec<bool> = blocks
        .iter()
        .map(|b| matches!(b.content, BlockContent::Todo { done: true, .. }))
        .collect();
    assert_eq!(done, [false, true, false, true, false, false]);
}
