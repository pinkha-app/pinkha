use super::*;
use crate::application::repository::LeafRepository;
use crate::application::unit_of_work::test_support::MockUnitOfWork;
use crate::domain::leaf::{ImageWidth, InlineStyle, Leaf, LeafMeta};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

/// One leaf, and how many times it was saved.
struct OneLeafRepo {
    leaf: Mutex<Leaf>,
    saves: AtomicU32,
}

impl OneLeafRepo {
    fn with(blocks: Vec<Block>) -> Self {
        let mut leaf = Leaf::new(text("Selection"));
        leaf.blocks = blocks;
        Self {
            leaf: Mutex::new(leaf),
            saves: AtomicU32::new(0),
        }
    }

    fn leaf(&self) -> Leaf {
        self.leaf.lock().unwrap().clone()
    }

    fn saves(&self) -> u32 {
        self.saves.load(Ordering::Relaxed)
    }

    fn id(&self) -> Uuid {
        self.leaf().id
    }

    fn outline(&self) -> String {
        outline(&self.leaf().blocks)
    }

    /// The ids of the blocks reading `names`, in the order given.
    fn ids(&self, names: &[&str]) -> Vec<Uuid> {
        names
            .iter()
            .map(|name| find(&self.leaf().blocks, name).unwrap())
            .collect()
    }

    fn paste(&self, at: Uuid, pasted: Vec<Block>) -> BlockSelectionOutcome {
        paste_blocks(&MockUnitOfWork::with_leaves(self), self.id(), at, pasted).unwrap()
    }

    fn edit(&self, names: &[&str], action: BlockSelectionAction) -> BlockSelectionOutcome {
        edit_blocks(
            &MockUnitOfWork::with_leaves(self),
            self.id(),
            &self.ids(names),
            action,
        )
        .unwrap()
    }

    fn move_before(&self, names: &[&str], before: Option<&str>) -> BlockSelectionOutcome {
        let before = before.map(|name| self.ids(&[name])[0]);
        move_blocks(
            &MockUnitOfWork::with_leaves(self),
            self.id(),
            &self.ids(names),
            before,
        )
        .unwrap()
    }
}

impl LeafRepository for OneLeafRepo {
    fn save(&self, leaf: &Leaf) -> Result<(), PinkhaError> {
        self.saves.fetch_add(1, Ordering::Relaxed);
        *self.leaf.lock().unwrap() = leaf.clone();
        Ok(())
    }
    fn load(&self, id: Uuid) -> Result<Leaf, PinkhaError> {
        let leaf = self.leaf();
        if leaf.id == id {
            Ok(leaf)
        } else {
            Err(PinkhaError::NotFound(id))
        }
    }
    fn list(&self) -> Result<Vec<LeafMeta>, PinkhaError> {
        Ok(vec![])
    }
    fn delete(&self, _: Uuid) -> Result<(), PinkhaError> {
        Ok(())
    }
    fn move_to_shelf(&self, _: Uuid, _: Option<Uuid>) -> Result<(), PinkhaError> {
        Ok(())
    }
    fn list_by_shelf(&self, _: Option<Uuid>) -> Result<Vec<LeafMeta>, PinkhaError> {
        Ok(vec![])
    }
}

fn text(s: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: s.to_string(),
        styles: vec![],
    }]
}

fn name_of(block: &Block) -> String {
    match &block.content {
        BlockContent::Image { file, .. } => file.clone(),
        BlockContent::Raw { markdown } => markdown.clone(),
        BlockContent::Divider => "---".to_string(),
        other => own_text(other)
            .unwrap_or_default()
            .into_iter()
            .map(|t| t.content)
            .collect(),
    }
}

fn find(blocks: &[Block], name: &str) -> Option<Uuid> {
    blocks.iter().find_map(|block| {
        if name_of(block) == name {
            Some(block.id)
        } else {
            find(&block.children, name)
        }
    })
}

/// `a[b c] d`: every block, children between brackets.
fn outline(blocks: &[Block]) -> String {
    blocks
        .iter()
        .map(|block| {
            if block.children.is_empty() {
                name_of(block)
            } else {
                format!("{}[{}]", name_of(block), outline(&block.children))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Reads an outline back into bulleted blocks.
fn blocks(outline: &str) -> Vec<Block> {
    fn level(chars: &mut std::iter::Peekable<std::str::Chars>) -> Vec<Block> {
        let mut blocks: Vec<Block> = Vec::new();
        let mut name = String::new();
        let flush = |name: &mut String, blocks: &mut Vec<Block>| {
            if !name.is_empty() {
                blocks.push(Block::new(BlockContent::BulletedListItem(text(name))));
                name.clear();
            }
        };
        while let Some(c) = chars.next() {
            match c {
                ' ' => flush(&mut name, &mut blocks),
                '[' => {
                    flush(&mut name, &mut blocks);
                    blocks.last_mut().unwrap().children = level(chars);
                }
                ']' => break,
                other => name.push(other),
            }
        }
        flush(&mut name, &mut blocks);
        blocks
    }
    level(&mut outline.chars().peekable())
}

fn image(file: &str) -> Block {
    Block::new(BlockContent::Image {
        file: file.to_string(),
        caption: vec![],
        width: ImageWidth::Full,
    })
}

// ── Type ──────────────────────────────────────────────────────────────────────

#[test]
fn a_change_of_type_keeps_the_text_its_styles_and_the_children() {
    let mut parent = Block::new(BlockContent::Text(vec![InlineText {
        content: "bold".to_string(),
        styles: vec![InlineStyle::Bold],
    }]));
    parent.color = Some("red".to_string());
    parent.children = blocks("child");
    let repo = OneLeafRepo::with(vec![parent]);

    let outcome = repo.edit(
        &["bold"],
        BlockSelectionAction::ChangeKind(BlockKind::Heading2),
    );

    assert_eq!((outcome.changed, outcome.skipped), (1, 0));
    let block = &outcome.blocks[0];
    assert_eq!(
        block.content,
        BlockContent::Heading {
            text: vec![InlineText {
                content: "bold".to_string(),
                styles: vec![InlineStyle::Bold]
            }],
            level: 2
        }
    );
    assert_eq!(block.color.as_deref(), Some("red"));
    assert_eq!(repo.outline(), "bold[child]");
}

#[test]
fn blocks_that_cannot_take_the_type_are_skipped_untouched() {
    let kept = vec![
        image("photo.jpg"),
        Block::new(BlockContent::Divider),
        Block::new(BlockContent::Raw {
            markdown: "| a |".to_string(),
        }),
        Block::new(BlockContent::Verse {
            reference: "a/a-1?v=1".to_string(),
            passage: None,
        }),
        Block::new(BlockContent::Embed {
            url: "https://example.org".to_string(),
        }),
        Block::new(BlockContent::Leaf { id: Uuid::new_v4() }),
        Block::new(BlockContent::Book { id: Uuid::new_v4() }),
        Block::new(BlockContent::Breadcrumb),
    ];
    let mut all = kept.clone();
    all.push(Block::new(BlockContent::Text(text("a"))));
    let ids: Vec<Uuid> = all.iter().map(|b| b.id).collect();
    let repo = OneLeafRepo::with(all);

    let outcome = edit_blocks(
        &MockUnitOfWork::with_leaves(&repo),
        repo.id(),
        &ids,
        BlockSelectionAction::ChangeKind(BlockKind::Todo),
    )
    .unwrap();

    assert_eq!((outcome.changed, outcome.skipped), (1, 8));
    assert_eq!(outcome.blocks[..8], kept[..]);
}

#[test]
fn every_type_reached_from_every_other_keeps_the_text() {
    let kinds = [
        BlockKind::Text,
        BlockKind::Heading1,
        BlockKind::Heading2,
        BlockKind::Heading3,
        BlockKind::Heading4,
        BlockKind::Heading5,
        BlockKind::Heading6,
        BlockKind::Quote,
        BlockKind::Callout,
        BlockKind::Todo,
        BlockKind::Bulleted,
        BlockKind::Numbered,
        BlockKind::Code,
    ];
    let mut sources: Vec<BlockContent> = kinds.iter().map(|k| content_of(*k, text("x"))).collect();
    sources.push(BlockContent::Code {
        language: "rust".to_string(),
        text: "x".to_string(),
    });
    for source in sources {
        for kind in kinds {
            let repo = OneLeafRepo::with(vec![Block::new(source.clone())]);
            let outcome = repo.edit(&["x"], BlockSelectionAction::ChangeKind(kind));
            assert_eq!(outcome.skipped, 0);
            assert_eq!(kind_of(&outcome.blocks[0].content), Some(kind));
            assert_eq!(repo.outline(), "x", "{source:?} to {kind:?}");
        }
    }
}

#[test]
fn a_block_already_of_the_type_keeps_its_state_and_nothing_is_saved() {
    let done = BlockContent::Todo {
        text: text("a"),
        done: true,
    };
    let repo = OneLeafRepo::with(vec![Block::new(done.clone())]);
    let outcome = repo.edit(&["a"], BlockSelectionAction::ChangeKind(BlockKind::Todo));
    assert_eq!((outcome.changed, outcome.skipped), (0, 0));
    assert_eq!(outcome.blocks[0].content, done);
    assert_eq!(repo.saves(), 0);
}

// ── Colours ───────────────────────────────────────────────────────────────────

#[test]
fn colours_apply_to_the_selected_blocks_in_one_save() {
    let repo = OneLeafRepo::with(blocks("a[b] c"));
    let red = Some("red".to_string());
    let outcome = repo.edit(&["b", "c"], BlockSelectionAction::SetTextColor(red.clone()));
    assert_eq!(outcome.changed, 2);
    assert_eq!(repo.saves(), 1);
    assert_eq!(outcome.blocks[0].color, None);
    assert_eq!(outcome.blocks[0].children[0].color, red);
    assert_eq!(outcome.blocks[1].color, red);

    let outcome = repo.edit(&["b", "c"], BlockSelectionAction::SetTextColor(None));
    assert_eq!(outcome.changed, 2);
    assert_eq!(outcome.blocks[1].color, None);
}

#[test]
fn a_text_colour_skips_a_block_without_text_and_a_background_does_not() {
    let repo = OneLeafRepo::with(vec![Block::new(BlockContent::Divider), image("p.jpg")]);
    let names = ["---", "p.jpg"];
    let outcome = repo.edit(
        &names,
        BlockSelectionAction::SetTextColor(Some("blue".to_string())),
    );
    assert_eq!((outcome.changed, outcome.skipped), (1, 1));
    let outcome = repo.edit(
        &names,
        BlockSelectionAction::SetBackgroundColor(Some("blue".to_string())),
    );
    assert_eq!((outcome.changed, outcome.skipped), (2, 0));
}

// ── Levels ────────────────────────────────────────────────────────────────────

fn after(outline: &str, names: &[&str], action: BlockSelectionAction) -> (String, u32, u32) {
    let repo = OneLeafRepo::with(blocks(outline));
    let outcome = repo.edit(names, action);
    (repo.outline(), outcome.changed, outcome.skipped)
}

#[test]
fn indenting_puts_a_run_under_the_block_before_it() {
    let indent = |outline, names: &[&str]| after(outline, names, BlockSelectionAction::Indent);
    assert_eq!(
        indent("a b c d", &["b", "c"]),
        ("a[b c] d".to_string(), 2, 0)
    );
    assert_eq!(indent("a b[c]", &["b", "c"]), ("a[b[c]]".to_string(), 1, 0));
    assert_eq!(
        indent("a b c d", &["b", "d"]),
        ("a[b] c[d]".to_string(), 2, 0)
    );
}

#[test]
fn a_run_that_opens_its_level_is_not_indented_and_keeps_its_shape() {
    assert_eq!(
        after("a b c", &["a", "b"], BlockSelectionAction::Indent),
        ("a b c".to_string(), 0, 2)
    );
}

#[test]
fn outdenting_keeps_the_order_and_stops_at_the_root() {
    let outdent = |outline, names: &[&str]| after(outline, names, BlockSelectionAction::Outdent);
    assert_eq!(
        outdent("a[b c] d", &["b", "c"]),
        ("a b c d".to_string(), 2, 0)
    );
    assert_eq!(outdent("a[b[c]]", &["c"]), ("a[b c]".to_string(), 1, 0));
    assert_eq!(outdent("a[b] c", &["b", "c"]), ("a b c".to_string(), 1, 1));
}

// ── Duplicate and delete ──────────────────────────────────────────────────────

#[test]
fn copies_follow_the_run_they_copy_with_new_ids() {
    let repo = OneLeafRepo::with(blocks("a[x] b c d"));
    let outcome = repo.edit(&["a", "x", "b", "d"], BlockSelectionAction::Duplicate);
    assert_eq!(repo.outline(), "a[x] b a[x] b c d d");
    assert_eq!(outcome.created.len(), 4);
    let mut ids = Vec::new();
    fn collect(blocks: &[Block], ids: &mut Vec<Uuid>) {
        for block in blocks {
            ids.push(block.id);
            collect(&block.children, ids);
        }
    }
    collect(&outcome.blocks, &mut ids);
    let distinct: HashSet<Uuid> = ids.iter().copied().collect();
    assert_eq!(distinct.len(), ids.len());
}

#[test]
fn deleting_spares_a_child_left_out_of_the_selection() {
    let delete = |outline, names: &[&str]| after(outline, names, BlockSelectionAction::Delete);
    assert_eq!(
        delete("a[b[c] d] e", &["a", "b"]),
        ("c d e".to_string(), 2, 0)
    );
    assert_eq!(delete("a[b] c", &["a", "b"]), ("c".to_string(), 2, 0));
}

#[test]
fn an_id_the_leaf_no_longer_holds_is_skipped() {
    let repo = OneLeafRepo::with(blocks("a"));
    let mut ids = repo.ids(&["a"]);
    ids.push(Uuid::new_v4());
    let outcome = edit_blocks(
        &MockUnitOfWork::with_leaves(&repo),
        repo.id(),
        &ids,
        BlockSelectionAction::Delete,
    )
    .unwrap();
    assert_eq!((outcome.changed, outcome.skipped), (1, 1));
}

// ── Move ──────────────────────────────────────────────────────────────────────

fn moved(outline: &str, names: &[&str], before: Option<&str>) -> String {
    let repo = OneLeafRepo::with(blocks(outline));
    repo.move_before(names, before);
    repo.outline()
}

#[test]
fn a_moved_block_brings_its_children() {
    assert_eq!(moved("a[b c] d e", &["a"], Some("e")), "d a[b c] e");
    assert_eq!(moved("a[b c] d e", &["a"], None), "d e a[b c]");
    assert_eq!(moved("a d[e] f[g[h]]", &["f"], Some("a")), "f[g[h]] a d[e]");
}

#[test]
fn a_moved_child_is_saved_where_it_was_dropped() {
    assert_eq!(moved("a[b c d] e", &["b"], Some("d")), "a[c b d] e");
    assert_eq!(moved("a[b c d] e", &["d"], Some("b")), "a[d b c] e");
}

#[test]
fn a_block_keeps_its_level_when_the_place_allows_it() {
    // Below the last child, above a root block: still a child, or a root.
    assert_eq!(moved("a[b c] d", &["b"], Some("d")), "a[c b] d");
    assert_eq!(moved("x a[b c] d", &["x"], Some("d")), "a[b c] x d");
    // Between two children there is only one level.
    assert_eq!(moved("a[b c] d", &["d"], Some("c")), "a[b d c]");
    // At the top there is only the root.
    assert_eq!(moved("a[b[c]]", &["c"], Some("a")), "c a[b]");
}

#[test]
fn dropping_a_block_where_it_was_changes_nothing() {
    for (outline, name, before) in [
        ("a[b] c", "b", Some("c")),
        ("a[b] c", "b", Some("b")),
        ("a[b c] d", "a", Some("b")),
        ("a[b c] d", "a", Some("c")),
        ("a[b c] d", "a", Some("d")),
        ("a b[c[d]]", "d", None),
        ("a b", "b", None),
    ] {
        let repo = OneLeafRepo::with(blocks(outline));
        let outcome = repo.move_before(&[name], before);
        assert_eq!(repo.outline(), outline, "{name} before {before:?}");
        assert_eq!(outcome.changed, 0);
        assert_eq!(repo.saves(), 0);
    }
}

#[test]
fn several_blocks_move_together_in_reading_order() {
    assert_eq!(moved("a b c d e", &["d", "b"], Some("a")), "b d a c e");
    assert_eq!(moved("a[b] c d", &["b", "d"], Some("a")), "b d a c");
}

#[test]
fn no_move_loses_a_block() {
    let start = "a[b[c d] e] f g[h]";
    let names = ["a", "b", "c", "d", "e", "f", "g", "h"];
    let sorted = |outline: String| {
        let mut letters: Vec<char> = outline.chars().filter(|c| c.is_alphabetic()).collect();
        letters.sort_unstable();
        letters
    };
    for first in names {
        for second in names {
            for before in names.iter().copied().map(Some).chain([None]) {
                let after = moved(start, &[first, second], before);
                assert_eq!(
                    sorted(after.clone()),
                    sorted(start.to_string()),
                    "{first} {second} before {before:?}: {after}"
                );
            }
        }
    }
}

// ── Undo ──────────────────────────────────────────────────────────────────────

#[test]
fn restoring_the_previous_tree_undoes_and_redoes_any_edit() {
    let actions = [
        BlockSelectionAction::ChangeKind(BlockKind::Quote),
        BlockSelectionAction::SetBackgroundColor(Some("green".to_string())),
        BlockSelectionAction::Indent,
        BlockSelectionAction::Outdent,
        BlockSelectionAction::Duplicate,
        BlockSelectionAction::Delete,
    ];
    for action in actions {
        let repo = OneLeafRepo::with(blocks("a[b c] d[e] f"));
        let before = repo.leaf().blocks;
        let edited = repo.edit(&["c", "e", "f"], action.clone());
        let uow = MockUnitOfWork::with_leaves(&repo);

        let undone = restore_blocks(&uow, repo.id(), edited.previous.clone()).unwrap();
        assert_eq!(undone.blocks, before, "{action:?}");
        assert_eq!(undone.previous, edited.blocks);

        let redone = restore_blocks(&uow, repo.id(), undone.previous).unwrap();
        assert_eq!(redone.blocks, edited.blocks, "{action:?}");
    }
}

// ── Paste ─────────────────────────────────────────────────────────────────────

#[test]
fn pasted_blocks_go_below_the_block_or_replace_an_empty_line() {
    let repo = OneLeafRepo::with(blocks("a[b] c"));
    let b = repo.ids(&["b"])[0];
    let outcome = repo.paste(b, blocks("x y[z]"));
    assert_eq!(repo.outline(), "a[b x y[z]] c");
    assert_eq!((outcome.changed, outcome.created.len()), (3, 3));

    let repo = OneLeafRepo::with(vec![Block::new(BlockContent::Text(vec![]))]);
    let empty = repo.leaf.lock().unwrap().blocks[0].id;
    repo.paste(empty, blocks("x"));
    assert_eq!(repo.outline(), "x");
}

// ── Copy and paste ────────────────────────────────────────────────────────────

fn copy(repo: &OneLeafRepo, names: &[&str]) -> CopiedBlocks {
    copy_blocks(
        &MockUnitOfWork::with_leaves(repo),
        repo.id(),
        &repo.ids(names),
    )
    .unwrap()
}

fn picture(caption: Vec<InlineText>) -> Block {
    Block::new(BlockContent::Image {
        file: "p.jpg".into(),
        caption,
        width: ImageWidth::Small,
    })
}

#[test]
fn copied_blocks_come_back_as_they_were_with_ids_of_their_own() {
    let mut item = Block::new(BlockContent::Todo {
        text: text("Milk"),
        done: true,
    });
    item.color = Some("red".into());
    item.background_color = Some("blue".into());
    item.children = vec![picture(text("Shelf"))];
    let end = Block::new(BlockContent::Text(text("End")));
    let repo = OneLeafRepo::with(vec![item.clone(), end.clone()]);

    let copied = copy(&repo, &["Milk", "p.jpg"]);
    assert_eq!(copied.blocks, vec![item.clone()]);
    assert_eq!(repo.saves(), 0);

    paste_copied_blocks(
        &MockUnitOfWork::with_leaves(&repo),
        repo.id(),
        end.id,
        copied.blocks,
    )
    .unwrap();
    let blocks = repo.leaf().blocks;
    assert_eq!(blocks.len(), 3);
    let mut pasted = blocks[2].clone();
    assert_ne!(pasted.id, item.id);
    assert_ne!(pasted.children[0].id, item.children[0].id);
    pasted.id = item.id;
    pasted.children[0].id = item.children[0].id;
    assert_eq!(pasted, item);
}

#[test]
fn a_child_copied_alone_leaves_its_parent_behind() {
    let mut parent = Block::new(BlockContent::BulletedListItem(text("Parent")));
    parent.children = vec![Block::new(BlockContent::BulletedListItem(text("Child")))];
    let repo = OneLeafRepo::with(vec![parent]);
    assert_eq!(copy(&repo, &["Child"]).text, "- Child");
    assert_eq!(copy(&repo, &["Parent"]).text, "- Parent");
    assert_eq!(
        copy(&repo, &["Parent", "Child"]).text,
        "- Parent\n  - Child"
    );
}

#[test]
fn other_apps_get_markdown_without_what_only_the_author_reads() {
    let secret = Block::new(BlockContent::Comment {
        text: "between us".into(),
    });
    let repo = OneLeafRepo::with(vec![
        Block::new(BlockContent::Heading {
            text: text("Plan"),
            level: 1,
        }),
        secret,
        Block::new(BlockContent::NumberedListItem(text("One"))),
        Block::new(BlockContent::NumberedListItem(text("Two"))),
        Block::new(BlockContent::Text(text("End"))),
    ]);
    let ids: Vec<Uuid> = repo.leaf().blocks.iter().map(|b| b.id).collect();
    let copied = copy_blocks(&MockUnitOfWork::with_leaves(&repo), repo.id(), &ids).unwrap();
    assert_eq!(copied.text, "# Plan\n\n1. One\n2. Two\n\nEnd");
    assert_eq!(copied.blocks, repo.leaf().blocks);
}

#[test]
fn a_lone_picture_is_copied_as_its_file() {
    let repo = OneLeafRepo::with(vec![
        picture(text("Cat")),
        Block::new(BlockContent::Text(text("End"))),
    ]);
    assert_eq!(copy(&repo, &["p.jpg"]).file.as_deref(), Some("p.jpg"));
    assert_eq!(copy(&repo, &["p.jpg", "End"]).file, None);
}
