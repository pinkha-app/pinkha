//! End to end (PHASE-2-VAULT-APP § 4): two « devices » — two stores, each
//! with its own index — on one vault folder, as an iPhone and a Mac on the
//! same iCloud Drive. An edit on one never silently undoes the other's.

use std::path::PathBuf;
use std::sync::Arc;

use chrono::FixedOffset;
use pinkha::application::error::PinkhaError;
use pinkha::application::repository::LeafRepository;
use pinkha::domain::leaf::{Block, BlockContent, InlineText, Leaf};
use pinkha::infrastructure::vault::store::{MarkdownVaultStore, StdFileSystem};
use uuid::Uuid;

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
        let _ = std::fs::remove_dir_all(self.0.with_extension("trash"));
    }
}

fn device(root: &std::path::Path) -> MarkdownVaultStore {
    MarkdownVaultStore::open(
        Arc::new(StdFileSystem::with_trash_folder(
            root,
            root.with_extension("trash"),
        )),
        ":memory:",
        Box::new(FixedOffset::east_opt(3600).expect("offset")),
    )
    .expect("open")
}

fn text(content: &str) -> BlockContent {
    BlockContent::Text(vec![InlineText {
        content: content.into(),
        styles: vec![],
    }])
}

fn body(leaf: &Leaf) -> Vec<String> {
    leaf.blocks
        .iter()
        .filter_map(|b| match &b.content {
            BlockContent::Text(runs) => Some(runs.iter().map(|r| r.content.as_str()).collect()),
            _ => None,
        })
        .collect()
}

#[test]
fn two_devices_editing_one_leaf_keep_both_versions() {
    let root = std::env::temp_dir().join(format!("pinkha-two-devices-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&root).expect("vault");
    let _cleanup = Folder(root.clone());

    let iphone = device(&root);
    let mut leaf = Leaf::new(vec![InlineText {
        content: "Pain".into(),
        styles: vec![],
    }]);
    leaf.blocks.push(Block::new(text("Farine.")));
    LeafRepository::save(&iphone, &leaf).expect("created on the iPhone");

    // The Mac opens the vault and edits the leaf.
    let mac = device(&root);
    let mut on_mac = LeafRepository::load(&mac, leaf.id).expect("on the Mac");
    let mut on_iphone = LeafRepository::load(&iphone, leaf.id).expect("on the iPhone");
    on_mac.blocks.push(Block::new(text("Eau, sel — le Mac.")));
    LeafRepository::save(&mac, &on_mac).expect("saved on the Mac");

    // The iPhone, still on the version it loaded, saves: refused.
    on_iphone
        .blocks
        .push(Block::new(text("Levain — l'iPhone.")));
    let refused = LeafRepository::save(&iphone, &on_iphone).unwrap_err();
    assert!(
        matches!(refused, PinkhaError::Conflict { .. }),
        "{refused:?}"
    );

    // « Keep both »: the iPhone's version beside the Mac's.
    let copy = iphone
        .keep_both(&on_iphone, "conflict, iPhone")
        .expect("keep both");
    iphone.refresh(None).expect("refresh");
    let original = LeafRepository::load(&iphone, leaf.id).expect("the Mac's version");
    assert_eq!(body(&original), ["Farine.", "Eau, sel — le Mac."]);
    let kept = LeafRepository::load(&iphone, copy).expect("the iPhone's version");
    assert_eq!(body(&kept), ["Farine.", "Levain — l'iPhone."]);

    // The Mac sees the copy appear; both devices carry on without conflict.
    mac.refresh(None).expect("refresh");
    assert_eq!(LeafRepository::list(&mac).expect("list").len(), 2);
    let mut again = LeafRepository::load(&iphone, leaf.id).expect("reload");
    again.blocks.push(Block::new(text("Repris sur l'iPhone.")));
    LeafRepository::save(&iphone, &again).expect("a save from the fresh text");
    let on_mac = LeafRepository::load(&mac, leaf.id).expect("the Mac reads it");
    assert_eq!(body(&on_mac).len(), 3);
}
