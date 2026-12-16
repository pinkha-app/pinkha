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
    LeafRepository::load(store, leaf.id).expect("load")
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
    let mut fresh = LeafRepository::load(&store, editing.id).expect("reload");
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
