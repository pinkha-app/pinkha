//! End to end (PHASE-2-VAULT-APP § 6, step R5): `PinkhaApi::open_vault` on
//! a folder on disk, through the foreign trait, a whole cycle — build a
//! library, close, let another app edit, reopen. And the classic library
//! beside it is not touched by a byte (risk 11 of § 9).

use std::path::PathBuf;
use std::sync::Arc;

use pinkha::PinkhaApi;
use pinkha::ffi::LocalVaultFiles;
use pinkha::infrastructure::vault::store::StdFileSystem;
use uuid::Uuid;

struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("pinkha-e2e-ffi-vault-{}", Uuid::new_v4()));
        for dir in ["Library", "Vaults/key", "Caches/key", "Trash"] {
            std::fs::create_dir_all(root.join(dir)).expect("folder");
        }
        Self(root)
    }

    fn open_vault(&self) -> PinkhaApi {
        let files = Arc::new(LocalVaultFiles::new(StdFileSystem::with_trash_folder(
            self.0.join("Library"),
            self.0.join("Trash"),
        )));
        PinkhaApi::open_vault(
            files,
            self.0
                .join("Vaults/key/index.db")
                .to_string_lossy()
                .into_owned(),
            self.0.join("Caches/key").to_string_lossy().into_owned(),
        )
        .expect("open_vault")
    }

    fn classic_db(&self) -> PathBuf {
        self.0.join("pinkha.db")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn text_block(text: &str) -> String {
    format!(r#"{{"Text":[{{"content":"{text}","styles":[]}}]}}"#)
}

fn bytes_of(path: &std::path::Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_default()
}

#[test]
fn a_vault_opened_through_the_ffi_lives_a_whole_cycle_beside_an_untouched_library() {
    let sandbox = Sandbox::new();

    // The classic library, as the app has it today.
    let classic =
        PinkhaApi::new(sandbox.classic_db().to_string_lossy().into_owned()).expect("classic");
    let kept = classic
        .create_leaf("Sept ans d'écrits".into())
        .expect("leaf");
    drop(classic);
    let before: Vec<Vec<u8>> = ["", "-wal", "-shm"]
        .iter()
        .map(|s| {
            bytes_of(&PathBuf::from(format!(
                "{}{s}",
                sandbox.classic_db().display()
            )))
        })
        .collect();

    // The vault, opt-in.
    let api = sandbox.open_vault();
    let shelf = api.create_shelf("Cuisine".into(), None).expect("shelf");
    let pain = api.create_leaf("Pain".into()).expect("leaf");
    api.add_block(pain.clone(), text_block("Farine, eau, sel."))
        .expect("block");
    api.move_leaf_to_shelf(pain.clone(), Some(shelf.id))
        .expect("shelve");
    api.create_book("Lectures".into()).expect("book");
    drop(api);
    let on_disk = sandbox.0.join("Library/Cuisine/Pain.md");
    assert!(
        std::fs::read_to_string(&on_disk)
            .expect("a Markdown file")
            .contains("Farine, eau, sel.")
    );

    // Obsidian edits the note and adds one while the app is closed.
    let text = std::fs::read_to_string(&on_disk).expect("text");
    std::fs::write(&on_disk, format!("{text}\nLevain : 100 g.\n")).expect("edit");
    std::fs::write(sandbox.0.join("Library/Focaccia.md"), "Huile d'olive.\n").expect("new");

    // Reopened on its index: the changes are there, the ids are kept.
    let api = sandbox.open_vault();
    let leaf = api.get_leaf_json(pain).expect("Pain, same id");
    assert!(leaf.contains("Levain : 100 g."));
    assert_eq!(api.list_leaves().expect("list").len(), 2);
    assert_eq!(api.vault_census().expect("census").live_books, 1);
    assert!(api.refresh_vault(None).expect("refresh").is_empty());
    drop(api);

    // The classic library did not move by a byte, and still opens.
    let after: Vec<Vec<u8>> = ["", "-wal", "-shm"]
        .iter()
        .map(|s| {
            bytes_of(&PathBuf::from(format!(
                "{}{s}",
                sandbox.classic_db().display()
            )))
        })
        .collect();
    assert_eq!(before, after);
    let classic =
        PinkhaApi::new(sandbox.classic_db().to_string_lossy().into_owned()).expect("classic again");
    assert!(classic.get_leaf_json(kept).is_ok());
    // No cache inside the vault: the verse passages go to the app's caches.
    assert!(!sandbox.0.join("Library/.pinkha").exists());
}
