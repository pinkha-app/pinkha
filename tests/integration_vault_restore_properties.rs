//! « Restore missing leaves » (PHASE-2-VAULT-APP § 6.3, step R7), as a
//! property: for any vault, and any loss that follows its snapshot — files
//! taken away by another app, some of their places taken by new notes,
//! other files edited — the restore
//!
//! - never changes a byte of a file that is there,
//! - writes back exactly the lost files whose place is free, byte for byte,
//! - leaves exactly the taken places to the files that took them,
//! - and does nothing the second time.

mod vault_support;

use std::collections::BTreeMap;

use pinkha::application::repository::LeafRepository;
use pinkha::application::shelf_repository::ShelfRepository;
use pinkha::domain::leaf::{InlineText, Leaf};
use pinkha::infrastructure::vault::store::{MarkdownVaultStore, VaultFileSystem};
use proptest::prelude::*;

const TITLES: [&str; 5] = ["Pain", "Levain", "Été", "Notes", "Journal"];

/// What happens to one file of the snapshot after it was taken.
#[derive(Debug, Clone, Copy)]
enum Loss {
    Keep,
    Take,
    /// Taken, then another note written at its place.
    TakeAndOccupy,
    /// Edited by another app.
    Edit,
}

fn loss() -> impl Strategy<Value = Loss> {
    prop_oneof![
        3 => Just(Loss::Keep),
        3 => Just(Loss::Take),
        1 => Just(Loss::TakeAndOccupy),
        1 => Just(Loss::Edit),
    ]
}

/// A leaf: its title, its shelf (none, the first, the second), composted.
fn leaf_spec() -> impl Strategy<Value = (usize, Option<usize>, bool)> {
    (0..TITLES.len(), prop::option::of(0..2usize), any::<bool>())
}

fn runs(text: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: text.to_string(),
        styles: vec![],
    }]
}

proptest! {
    #![proptest_config(vault_support::proptest_ci::config(64))]

    #[test]
    fn restore_writes_back_exactly_the_missing_files_and_touches_nothing_else(
        leaves in prop::collection::vec(leaf_spec(), 1..8),
        losses in prop::collection::vec(loss(), 12),
    ) {
        let (store, fs) = MarkdownVaultStore::in_memory().expect("vault");
        let shelves = [
            ShelfRepository::create(&store, "Cuisine", None).expect("shelf"),
            ShelfRepository::create(&store, "Lectures", None).expect("shelf"),
        ];
        for (title, shelf, composted) in &leaves {
            let leaf = Leaf::new(runs(TITLES[*title]));
            LeafRepository::save(&store, &leaf).expect("save");
            if let Some(shelf) = shelf {
                LeafRepository::move_to_shelf(&store, leaf.id, Some(shelves[*shelf].id))
                    .expect("shelve");
            }
            if *composted {
                LeafRepository::delete(&store, leaf.id).expect("discard");
            }
        }
        let snapshot = store.capture().expect("capture");
        let snapshot_bytes: BTreeMap<String, Vec<u8>> = snapshot
            .iter()
            .filter_map(|f| f.bytes.clone().map(|b| (f.path.clone(), b)))
            .collect();

        // The loss.
        let mut expect_restored = Vec::new();
        let mut expect_taken = Vec::new();
        for (i, (path, _)) in snapshot_bytes.iter().enumerate() {
            let is_leaf = path.ends_with(".md");
            match losses[i % losses.len()] {
                Loss::Keep => {}
                Loss::Take => {
                    fs.take_externally(path).expect("take");
                    expect_restored.push(path.clone());
                }
                Loss::TakeAndOccupy if is_leaf => {
                    fs.take_externally(path).expect("take");
                    fs.write_externally(path, &format!("Someone else, {i}.\n"))
                        .expect("occupy");
                    expect_taken.push(path.clone());
                }
                Loss::Edit if is_leaf => {
                    let text = fs.read(path).expect("text");
                    fs.write_externally(path, &format!("{text}\nEdited {i}.\n"))
                        .expect("edit");
                }
                Loss::TakeAndOccupy | Loss::Edit => {}
            }
        }
        let before = fs.files();

        let report = store.restore_missing(&snapshot).expect("restore");
        let after = fs.files();
        for (path, text) in &before {
            prop_assert_eq!(after.get(path), Some(text), "{} was there: untouched", path);
        }
        prop_assert_eq!(&report.restored, &expect_restored);
        prop_assert_eq!(&report.path_taken, &expect_taken);
        for path in &expect_restored {
            prop_assert_eq!(
                after.get(path).map(|t| t.as_bytes().to_vec()),
                snapshot_bytes.get(path).cloned(),
                "{} back byte for byte", path
            );
        }
        prop_assert!(after.keys().all(|p| !p.starts_with(".pinkha/restore/")));
        prop_assert_eq!(report.damaged, 0);

        // Once more: nothing is missing any more, nothing moves.
        let again = store.restore_missing(&snapshot).expect("again");
        prop_assert!(again.restored.is_empty());
        prop_assert_eq!(fs.files(), after);
    }
}
