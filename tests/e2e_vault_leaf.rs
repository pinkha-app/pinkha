//! A life of a leaf between Pinkha and Obsidian, end to end on the codec
//! (`VAULT-FORMAT.md` §§ 1.2, 1.3, 5.4, 16): created in Pinkha, edited in
//! Obsidian, edited again in Pinkha, linked to, renamed, read in another
//! time zone. At each step, only what changed changes in the file.

use pinkha::domain::leaf::{BlockContent, InlineStyle, InlineText, Leaf};
use pinkha::infrastructure::vault::dates::WallClockZone;
use pinkha::infrastructure::vault::leaf_format::{
    LinkTable, LinkTarget, ParseContext, ParsedLeaf, WriteContext, parse_leaf, write_leaf,
};
use uuid::Uuid;
use vault_support::zones::{MONTREAL, PARIS};

mod vault_support;

const PAIN: Uuid = Uuid::from_u128(0xA1);
const JOURNAL: Uuid = Uuid::from_u128(0xB2);

fn text(s: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: s.into(),
        styles: vec![],
    }]
}

fn vault(pain_name: &str) -> LinkTable {
    let mut table = LinkTable::default();
    table.leaves.insert(
        PAIN,
        LinkTarget {
            path: pain_name.into(),
            title: pain_name.into(),
            is_subpage: false,
        },
    );
    table.leaves.insert(
        JOURNAL,
        LinkTarget {
            path: "Journal".into(),
            title: "Journal".into(),
            is_subpage: false,
        },
    );
    table
}

fn read(file: &str, links: &LinkTable, zone: &dyn WallClockZone) -> ParsedLeaf {
    let ctx = ParseContext {
        file_stem: "Journal",
        relative_path: "Journal.md",
        zone,
        links,
        shelf_id: None,
        parent_leaf_id: None,
    };
    parse_leaf(file, &ctx).expect("the file reads")
}

fn save(
    leaf: &Leaf,
    links: &LinkTable,
    zone: &dyn WallClockZone,
    previous: Option<&ParsedLeaf>,
) -> String {
    let refs = previous.map(|p| p.block_refs.clone()).unwrap_or_default();
    let ctx = WriteContext {
        file_stem: "Journal",
        zone,
        links,
        block_refs: &refs,
        previous: previous.map(|p| &p.source),
        deleted_at: None,
        row: None,
    };
    write_leaf(leaf, &ctx)
}

#[test]
fn a_leaf_goes_back_and_forth_with_obsidian_and_only_what_changes_moves() {
    let paris = PARIS;
    let montreal = MONTREAL;
    let links = vault("Pain");

    // 1. Created in Pinkha, in Paris, with a link to another leaf.
    let mut leaf = Leaf::new(text("Journal"));
    leaf.id = JOURNAL;
    leaf.created_at = Some("2026-12-16T08:30:00.250+00:00".into());
    leaf.add_block(BlockContent::Heading {
        text: text("Lundi"),
        level: 2,
    });
    leaf.add_block(BlockContent::Text(vec![
        InlineText {
            content: "Fait du ".into(),
            styles: vec![],
        },
        InlineText {
            content: "Pain".into(),
            styles: vec![InlineStyle::Link(format!("pinkha://leaf/{PAIN}"))],
        },
        InlineText {
            content: ".".into(),
            styles: vec![],
        },
    ]));
    leaf.add_block(BlockContent::Todo {
        text: text("acheter de la farine"),
        done: false,
    });
    let first = save(&leaf, &links, &paris, None);
    assert_eq!(
        first,
        "---\nid: 00000000-0000-0000-0000-0000000000b2\ncreated: 2026-12-16T09:30\n\
         pinkha_created: 2026-12-16T09:30:00.250+01:00\n---\n\n## Lundi\n\nFait du [[Pain]].\n\n\
         - [ ] acheter de la farine\n"
    );

    // 2. Edited in Obsidian: a tag, a table, a property, the task ticked.
    let in_obsidian = first
        .replace("- [ ] acheter", "- [x] acheter")
        .replace("---\n\n## Lundi", "tags:\n  - cuisine\n---\n\n## Lundi")
        + "\n| farine | g |\n| --- | --- |\n| T80 | 500 |\n\n#cuisine\n";
    let read_back = read(&in_obsidian, &links, &paris);
    assert!(!read_back.edited_outside);
    assert!(matches!(
        read_back.leaf.blocks[2].content,
        BlockContent::Todo { done: true, .. }
    ));
    // Reading writes nothing (§ 1.3).
    assert_eq!(
        save(&read_back.leaf, &links, &paris, Some(&read_back)),
        in_obsidian
    );

    // 3. Edited again in Pinkha, in Montreal: one word of the heading.
    let mut edited = read_back.leaf.clone();
    edited.blocks[0].content = BlockContent::Heading {
        text: text("Mardi"),
        level: 2,
    };
    let second = save(&edited, &links, &montreal, Some(&read_back));
    assert_eq!(second, in_obsidian.replace("## Lundi", "## Mardi"));

    // 4. The other leaf is renamed: the link is written anew, nothing else.
    let renamed = vault("Pain au levain");
    let after_second = read(&second, &links, &montreal);
    let mut relinked = after_second.leaf.clone();
    relinked.blocks[1].content = BlockContent::Text(vec![
        InlineText {
            content: "Fait du ".into(),
            styles: vec![],
        },
        InlineText {
            content: "Pain au levain".into(),
            styles: vec![InlineStyle::Link(format!("pinkha://leaf/{PAIN}"))],
        },
        InlineText {
            content: ".".into(),
            styles: vec![],
        },
    ]);
    let third = save(&relinked, &renamed, &montreal, Some(&after_second));
    assert_eq!(third, second.replace("[[Pain]]", "[[Pain au levain]]"));

    // 5. Read back in Paris, after a change of offset (summer): same instant,
    //    nothing to rewrite.
    let summer = read(&third, &renamed, &paris);
    assert!(!summer.edited_outside);
    assert_eq!(
        summer.leaf.created_at.as_deref(),
        Some("2026-12-16T09:30:00.250+01:00")
    );
    assert_eq!(save(&summer.leaf, &renamed, &paris, Some(&summer)), third);
}
