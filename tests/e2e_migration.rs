//! The migration to a vault from end to end, as the author's dry run does
//! it: `pinkha-migrate` on a library file, then the vault opened by the app's
//! API, used, and the classic library still byte for byte what it was.

mod vault_support;

use std::process::Command;
use std::sync::Arc;

use pinkha::PinkhaApi;
use pinkha::ffi::LocalVaultFiles;
use pinkha::infrastructure::vault::store::{Fingerprint, StdFileSystem};
use vault_support::migration_library;

fn sha(path: &std::path::Path) -> String {
    Fingerprint::of(&std::fs::read(path).expect("read")).into_string()
}

#[test]
fn the_cli_migrates_a_copy_and_the_vault_opens_and_works() {
    let library = migration_library::build();
    let before = sha(&library.db);
    let vault = library.dir.join("Vault");
    let work = library.dir.join("Work");

    let output = Command::new(env!("CARGO_BIN_EXE_pinkha-migrate"))
        .arg(&library.db)
        .arg(&vault)
        .arg("--work")
        .arg(&work)
        .arg("--covers")
        .arg(&library.covers)
        .arg("--images")
        .arg(&library.images)
        .output()
        .expect("run pinkha-migrate");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("verdict   CLEAN"), "{stdout}");
    // Counts and codes, never content.
    for title in ["Every block", "Dune", "Sourdough", "Kitchen"] {
        assert!(!stdout.contains(title), "{title} printed");
    }
    // The file given was copied, never opened.
    assert_eq!(sha(&library.db), before);
    assert!(work.join("library-copy.db").is_file());

    // A second run into the same folder refuses: it is migrated.
    let again = Command::new(env!("CARGO_BIN_EXE_pinkha-migrate"))
        .arg(&library.db)
        .arg(&vault)
        .arg("--work")
        .arg(library.dir.join("Work 2"))
        .output()
        .expect("run again");
    assert!(!again.status.success());

    // The vault opens as the app opens it, and takes an edit.
    let host = Arc::new(LocalVaultFiles::new(StdFileSystem::new(&vault)));
    let api = PinkhaApi::open_vault(
        host,
        work.join("index.sqlite").to_string_lossy().into_owned(),
        work.join("caches").to_string_lossy().into_owned(),
    )
    .expect("open the vault");
    let snapshot = api.library_snapshot().expect("library");
    assert!(!snapshot.all_leaves.is_empty());
    let id = api
        .create_leaf("Written after the switch".into())
        .expect("create");
    api.update_leaf_title(id, "Renamed after the switch".into())
        .expect("rename");
    assert!(vault.join("Renamed after the switch.md").is_file());

    // The classic library did not move.
    assert_eq!(sha(&library.db), before);
}
