//! The fingerprint guard (PHASE-2-VAULT-APP § 4.3, risk 2 of § 9): a save
//! never applies the editor's old model over a file changed elsewhere.

use super::*;
use crate::application::repository::LeafRepository;
use crate::domain::leaf::Leaf;

fn runs(text: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: text.into(),
        styles: vec![],
    }]
}

fn leaf_with(store: &MarkdownVaultStore, title: &str, body: &str) -> Leaf {
    let mut leaf = Leaf::new(runs(title));
    leaf.blocks
        .push(crate::domain::leaf::Block::new(BlockContent::Text(runs(
            body,
        ))));
    LeafRepository::save(store, &leaf).expect("save");
    store.load_for_editing(leaf.id).expect("load")
}

#[test]
fn a_save_after_a_change_made_elsewhere_fails_and_writes_nothing() {
    let (store, fs) = MarkdownVaultStore::in_memory().expect("store");
    let mut editing = leaf_with(&store, "Pain", "Farine.");
    let path = store.leaf_path(editing.id).expect("path").expect("indexed");

    // Obsidian, on the Mac, adds a line while the editor holds the leaf.
    let elsewhere = format!("{}\nAjouté sur le Mac.\n", fs.read(&path).expect("text"));
    fs.write_externally(&path, &elsewhere).expect("edit");
    fs.clear_writes();

    editing.blocks[0].content = BlockContent::Text(runs("Farine, eau."));
    let refused = LeafRepository::save(&store, &editing).unwrap_err();
    assert!(
        matches!(refused, PinkhaError::Conflict { leaf_id } if leaf_id == editing.id),
        "{refused:?}"
    );
    assert_eq!(
        fs.read(&path).expect("text"),
        elsewhere,
        "not one byte lost"
    );
    assert!(fs.writes().is_empty(), "{:?}", fs.writes());

    // Loaded again, the editor sees both and saves without conflict.
    let mut fresh = store.load_for_editing(editing.id).expect("reload");
    fresh.blocks[0].content = BlockContent::Text(runs("Farine, eau."));
    LeafRepository::save(&store, &fresh).expect("save from the fresh text");
    let text = fs.read(&path).expect("text");
    assert!(text.contains("Farine, eau.") && text.contains("Ajouté sur le Mac."));
}

#[test]
fn the_editors_own_saves_and_pinkhas_own_rewrites_are_not_conflicts() {
    let (store, _fs) = MarkdownVaultStore::in_memory().expect("store");
    let mut editing = leaf_with(&store, "Pain", "Farine.");
    for body in ["Un.", "Deux.", "Trois."] {
        editing.blocks[0].content = BlockContent::Text(runs(body));
        LeafRepository::save(&store, &editing).expect("successive saves");
    }
    // The app pins it, renames it from the Library: the editor keeps going.
    LeafRepository::set_pinned(&store, editing.id, true).expect("pin");
    editing.pinned_at = LeafRepository::load_meta(&store, editing.id)
        .expect("meta")
        .pinned_at;
    editing.blocks[0].content = BlockContent::Text(runs("Quatre."));
    LeafRepository::save(&store, &editing).expect("after a pin");
    editing.title = runs("Pain de campagne");
    LeafRepository::save(&store, &editing).expect("a rename");
    editing.blocks[0].content = BlockContent::Text(runs("Cinq."));
    LeafRepository::save(&store, &editing).expect("after a rename");
}

#[test]
fn a_rewrite_by_pinkha_does_not_hide_a_change_made_elsewhere() {
    let (store, fs) = MarkdownVaultStore::in_memory().expect("store");
    let editing = leaf_with(&store, "Pain", "Farine.");
    let path = store.leaf_path(editing.id).expect("path").expect("indexed");
    let elsewhere = format!("{}\nAjouté ailleurs.\n", fs.read(&path).expect("text"));
    fs.write_externally(&path, &elsewhere).expect("edit");
    // The Library pins it: that rewrite starts from the file as it is now.
    LeafRepository::set_pinned(&store, editing.id, true).expect("pin");
    assert!(fs.read(&path).expect("text").contains("Ajouté ailleurs."));
    // The editor's model is still the old one: its save is refused.
    assert!(matches!(
        LeafRepository::save(&store, &editing),
        Err(PinkhaError::Conflict { .. })
    ));
}

#[test]
fn keeping_both_puts_the_editors_version_beside_the_original() {
    let (store, fs) = MarkdownVaultStore::in_memory().expect("store");
    let mut editing = leaf_with(&store, "Pain", "Farine.");
    let path = store.leaf_path(editing.id).expect("path").expect("indexed");
    let elsewhere = format!("{}\nVersion du Mac.\n", fs.read(&path).expect("text"));
    fs.write_externally(&path, &elsewhere).expect("edit");
    editing.blocks[0].content = BlockContent::Text(runs("Version de l'iPhone."));
    assert!(LeafRepository::save(&store, &editing).is_err());

    let copy = store
        .keep_both(&editing, "conflict, iPhone")
        .expect("keep both");
    assert_ne!(copy, editing.id);
    assert_eq!(fs.read(&path).expect("original"), elsewhere, "untouched");
    let kept = LeafRepository::load(&store, copy).expect("the copy");
    assert_eq!(plain(&kept.title), "Pain (conflict, iPhone)");
    let copy_path = store.leaf_path(copy).expect("path").expect("indexed");
    assert_eq!(paths::parent(&copy_path), paths::parent(&path));
    assert!(
        fs.read(&copy_path)
            .expect("copy")
            .contains("Version de l'iPhone.")
    );
    assert!(
        !fs.read(&copy_path)
            .expect("copy")
            .contains(&editing.id.to_string())
    );
    assert!(
        store.keep_both(&Leaf::new(runs("x")), "s").is_err(),
        "no original"
    );
}

#[test]
fn keeping_another_version_copies_it_byte_for_byte_under_a_new_id() {
    let (store, fs) = MarkdownVaultStore::in_memory().expect("store");
    let leaf = leaf_with(&store, "Pain", "Farine.");
    let path = store.leaf_path(leaf.id).expect("path").expect("indexed");
    let other = format!(
        "{}\nUne ligne   aux  espaces   gardés.\n\n*  une liste à la Obsidian\n",
        fs.read(&path).expect("text")
    );
    let copy = store
        .keep_version_copy(leaf.id, &other, "conflict, Mac")
        .expect("copy");
    assert_ne!(copy, leaf.id);
    let copy_path = store.leaf_path(copy).expect("path").expect("indexed");
    assert!(
        copy_path.ends_with("Pain (conflict, Mac).md"),
        "{copy_path}"
    );
    let text = fs.read(&copy_path).expect("copy");
    assert!(text.contains("Une ligne   aux  espaces   gardés."));
    assert!(text.contains("*  une liste à la Obsidian"));
    assert!(text.contains(&copy.to_string()) && !text.contains(&leaf.id.to_string()));
    assert_eq!(LeafRepository::list(&store).expect("list").len(), 2);
    assert!(
        store
            .keep_version_copy(Uuid::new_v4(), &other, "x")
            .is_err()
    );
}

/// `text` with `paragraph` as the first block of its body: every block
/// after it moves one place down, so the ids derived from positions move.
fn with_first_paragraph(text: &str, paragraph: &str) -> String {
    let body = text
        .strip_prefix("---\n")
        .and_then(|rest| rest.find("\n---\n").map(|end| 4 + end + 5))
        .unwrap_or(0);
    format!("{}{paragraph}\n\n{}", &text[..body], &text[body..])
}

fn ids(leaf: &Leaf) -> Vec<Uuid> {
    leaf.blocks.iter().map(|b| b.id).collect()
}

#[test]
fn an_edit_meets_a_change_made_elsewhere_before_it_reads_the_leaf() {
    let (store, fs) = MarkdownVaultStore::in_memory().expect("store");
    let mut leaf = Leaf::new(runs("Pain"));
    for body in ["Farine.", "Eau.", "Sel."] {
        leaf.blocks
            .push(crate::domain::leaf::Block::new(BlockContent::Text(runs(
                body,
            ))));
    }
    LeafRepository::save(&store, &leaf).expect("save");
    let editing = store.load_for_editing(leaf.id).expect("serve");
    store
        .ensure_unchanged_since_served(leaf.id)
        .expect("nothing changed elsewhere");

    let path = store.leaf_path(leaf.id).expect("path").expect("indexed");
    let elsewhere = with_first_paragraph(&fs.read(&path).expect("text"), "Levain.");
    fs.write_externally(&path, &elsewhere).expect("edit");
    fs.clear_writes();

    // Why the check comes first: the load each edit makes deals the ids of
    // the blocks again, and the editor's ids no longer name them.
    let reloaded = LeafRepository::load(&store, leaf.id).expect("load");
    assert!(
        ids(&editing).iter().any(|id| !ids(&reloaded).contains(id)),
        "the derived ids moved"
    );
    let refused = store.ensure_unchanged_since_served(leaf.id).unwrap_err();
    assert!(
        matches!(refused, PinkhaError::Conflict { leaf_id } if leaf_id == leaf.id),
        "{refused:?}"
    );
    assert!(fs.writes().is_empty(), "{:?}", fs.writes());
    assert_eq!(fs.read(&path).expect("text"), elsewhere);

    // A leaf no editor was served has no model to protect.
    let other = Leaf::new(runs("Levain"));
    LeafRepository::save(&store, &other).expect("save");
    store
        .ensure_unchanged_since_served(other.id)
        .expect("never served");
    // Served again, the editor edits from the new text.
    store.load_for_editing(leaf.id).expect("reload");
    store
        .ensure_unchanged_since_served(leaf.id)
        .expect("served the current text");
    // A leaf that went away is not found, not in conflict.
    LeafRepository::delete(&store, leaf.id).expect("discard");
    assert!(matches!(
        store.ensure_unchanged_since_served(leaf.id),
        Err(PinkhaError::NotFound(id)) if id == leaf.id
    ));
}

#[test]
fn the_editors_own_saves_keep_the_check_quiet() {
    let (store, _fs) = MarkdownVaultStore::in_memory().expect("store");
    let mut editing = leaf_with(&store, "Pain", "Farine.");
    for body in ["Un.", "Deux."] {
        editing.blocks[0].content = BlockContent::Text(runs(body));
        LeafRepository::save(&store, &editing).expect("save");
        store
            .ensure_unchanged_since_served(editing.id)
            .expect("the served text follows the editor's saves");
    }
    LeafRepository::set_pinned(&store, editing.id, true).expect("pin");
    store
        .ensure_unchanged_since_served(editing.id)
        .expect("and Pinkha's own rewrites");
}

#[test]
fn block_ids_survive_the_reload_of_each_edit_while_the_file_is_unchanged() {
    let (store, _fs) = MarkdownVaultStore::in_memory().expect("store");
    let mut leaf = Leaf::new(runs("Pain"));
    for body in ["Farine.", "Eau.", "Sel."] {
        leaf.blocks
            .push(crate::domain::leaf::Block::new(BlockContent::Text(runs(
                body,
            ))));
    }
    LeafRepository::save(&store, &leaf).expect("save");
    let served = ids(&store.load_for_editing(leaf.id).expect("serve"));
    assert_eq!(served, ids(&leaf));

    // Each edit as the FFI makes it: check, load, change, save.
    let edit = |change: &dyn Fn(&mut Leaf)| {
        store
            .ensure_unchanged_since_served(leaf.id)
            .expect("unchanged");
        let mut loaded = LeafRepository::load(&store, leaf.id).expect("load");
        change(&mut loaded);
        LeafRepository::save(&store, &loaded).expect("save");
    };
    // Removing the first block moves every other one up a place…
    edit(&|l: &mut Leaf| {
        l.blocks.remove(0);
    });
    let after_delete = ids(&LeafRepository::load(&store, leaf.id).expect("load"));
    assert_eq!(after_delete, served[1..], "the rest keep their ids");
    // …inserting one moves them down…
    let fresh = crate::domain::leaf::Block::new(BlockContent::Text(runs("Levain.")));
    let fresh_id = fresh.id;
    edit(&move |l: &mut Leaf| l.blocks.insert(0, fresh.clone()));
    let after_insert = ids(&LeafRepository::load(&store, leaf.id).expect("load"));
    assert_eq!(after_insert, [&[fresh_id], &served[1..]].concat());
    // …and reordering swaps them: every id still names its block.
    edit(&|l: &mut Leaf| l.blocks.reverse());
    let reloaded = LeafRepository::load(&store, leaf.id).expect("load");
    let texts: Vec<_> = reloaded
        .blocks
        .iter()
        .map(|b| (b.id, body_text(std::slice::from_ref(b))))
        .collect();
    assert_eq!(
        texts,
        vec![
            (served[2], "Sel.\n".to_string()),
            (served[1], "Eau.\n".to_string()),
            (fresh_id, "Levain.\n".to_string()),
        ]
    );
}

#[test]
fn the_kept_block_ids_hold_only_for_the_text_they_were_made_for() {
    let (store, fs) = MarkdownVaultStore::in_memory().expect("store");
    let mut leaf = Leaf::new(runs("Pain"));
    for body in ["Farine.", "Eau."] {
        leaf.blocks
            .push(crate::domain::leaf::Block::new(BlockContent::Text(runs(
                body,
            ))));
    }
    LeafRepository::save(&store, &leaf).expect("save");
    let path = store.leaf_path(leaf.id).expect("path").expect("indexed");
    let elsewhere = with_first_paragraph(&fs.read(&path).expect("text"), "Levain.");
    fs.write_externally(&path, &elsewhere).expect("edit");

    // The editor reopens the leaf: the first load after the change sees it…
    let served = ids(&store.load_for_editing(leaf.id).expect("serve"));
    // …and every later load of the same text gives the same ids, though
    // the index now knows that text: the ids kept for the old one are not
    // dealt to the blocks that took their places.
    for _ in 0..2 {
        let again = LeafRepository::load(&store, leaf.id).expect("load");
        assert_eq!(ids(&again), served);
    }
    assert!(
        !served.contains(&leaf.blocks[0].id),
        "« Levain. » does not take the id « Farine. » had"
    );
}

/// The text after the frontmatter: what « Apply to all leaves » must not
/// touch, byte for byte.
fn body_of(text: &str) -> &str {
    let start = text
        .strip_prefix("---\n")
        .and_then(|rest| rest.find("\n---\n").map(|end| 4 + end + 5))
        .unwrap_or(0);
    &text[start..]
}

#[test]
fn apply_to_all_rewrites_only_the_frontmatter_and_respects_the_guard() {
    let (store, fs) = MarkdownVaultStore::in_memory().expect("store");
    let mut open = Leaf::new(runs("Ouverte"));
    open.theme = Some("calme".into());
    open.blocks
        .push(crate::domain::leaf::Block::new(BlockContent::Text(runs(
            "Le corps, tel quel.",
        ))));
    LeafRepository::save(&store, &open).expect("save");
    let mut stale = Leaf::new(runs("Changée ailleurs"));
    stale.theme = Some("papier".into());
    LeafRepository::save(&store, &stale).expect("save");

    // The editor holds both; Obsidian then edits the second one.
    store.load_for_editing(open.id).expect("serve");
    store.load_for_editing(stale.id).expect("serve");
    let open_path = store.leaf_path(open.id).expect("path").expect("indexed");
    let stale_path = store.leaf_path(stale.id).expect("path").expect("indexed");
    let before = fs.read(&open_path).expect("text");
    let elsewhere = with_first_paragraph(&fs.read(&stale_path).expect("text"), "Ajouté.");
    fs.write_externally(&stale_path, &elsewhere).expect("edit");

    assert_eq!(
        LeafRepository::clear_all_rendering_overrides(&store).expect("reset"),
        1,
        "the leaf changed elsewhere is refused, not counted, and stops nothing"
    );

    let after = fs.read(&open_path).expect("text");
    assert!(before.contains("pinkha_theme") && !after.contains("pinkha_theme"));
    assert_eq!(
        body_of(&after),
        body_of(&before),
        "the body is not rewritten"
    );
    store
        .ensure_unchanged_since_served(open.id)
        .expect("Pinkha's own rewrite keeps the editor served");
    assert_eq!(
        fs.read(&stale_path).expect("text"),
        elsewhere,
        "not one byte of the change made elsewhere is lost"
    );
}
