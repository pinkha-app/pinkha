//! `PinkhaApi` on a vault, through the foreign trait (PHASE-2-VAULT-APP
//! § 1, § 6.2, step R5). The host is played by a Rust implementation of
//! `VaultFiles` (what `WithForeign` allows) over a vault in memory: every
//! call crosses the adapter and the FFI error mapping, as on the iPhone.

use std::sync::Arc;

use pinkha::ffi::LocalVaultFiles;
use pinkha::infrastructure::vault::store::{Download, MemoryFileSystem, VaultFileSystem};
use pinkha::{PinkhaApi, PinkhaError};
use uuid::Uuid;

struct Vault {
    api: PinkhaApi,
    host: Arc<LocalVaultFiles<MemoryFileSystem>>,
    cache: std::path::PathBuf,
}

impl Vault {
    fn open() -> Self {
        let host = Arc::new(LocalVaultFiles::new(MemoryFileSystem::new()));
        let cache = std::env::temp_dir().join(format!("pinkha-ffi-cache-{}", Uuid::new_v4()));
        let api = PinkhaApi::open_vault(
            host.clone(),
            ":memory:".to_string(),
            cache.to_string_lossy().into_owned(),
        )
        .expect("open_vault");
        Self { api, host, cache }
    }

    fn files(&self) -> &MemoryFileSystem {
        self.host.inner()
    }

    fn path_of(&self, title: &str) -> String {
        self.files()
            .files()
            .into_keys()
            .find(|p| p.ends_with(&format!("{title}.md")))
            .unwrap_or_else(|| panic!("no file for {title}"))
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.cache);
    }
}

fn text_block(text: &str) -> String {
    format!(r#"{{"Text":[{{"content":"{text}","styles":[]}}]}}"#)
}

#[test]
fn the_library_works_through_the_foreign_trait() {
    let vault = Vault::open();
    let api = &vault.api;
    assert!(api.is_vault());
    let shelf = api.create_shelf("Cuisine".into(), None).expect("shelf");
    let pain = api.create_leaf("Pain".into()).expect("leaf");
    api.add_block(pain.clone(), text_block("Farine, eau, sel."))
        .expect("block");
    api.move_leaf_to_shelf(pain.clone(), Some(shelf.id.clone()))
        .expect("shelve");
    let levain = api.create_leaf("Levain".into()).expect("leaf");
    let book = api.create_book("Lectures".into()).expect("book");

    let snapshot = api.library_snapshot().expect("snapshot");
    assert_eq!(snapshot.all_leaves.len(), 2);
    assert_eq!(snapshot.root_leaves.len(), 1, "Levain only");
    assert_eq!(snapshot.books.len(), 1);
    assert_eq!(snapshot.shelves.len(), 1);
    assert!(vault.files().files().contains_key("Cuisine/Pain.md"));
    assert!(api.get_book_json(book).is_ok());
    let found = api.super_search("farine".into()).expect("search");
    assert_eq!(found.leaves_by_content.len(), 1);

    api.delete_leaf(levain.clone()).expect("discard");
    assert_eq!(api.list_deleted_leaves().expect("compost").len(), 1);
    api.restore_leaf(levain).expect("restore");

    let census = api.vault_census().expect("census");
    assert_eq!(
        (census.live_leaves, census.live_books, census.live_shelves),
        (2, 1, 1)
    );
    // Nothing changed elsewhere: nothing to refresh.
    assert!(api.refresh_vault(None).expect("refresh").is_empty());
}

#[test]
fn a_bold_book_description_survives_the_vault() {
    let vault = Vault::open();
    let book = vault.api.create_book("Lectures".into()).expect("book");
    let runs = r#"[{"content":"Read ","styles":[]},{"content":"slowly","styles":["Bold"]}]"#;
    vault
        .api
        .update_book_description_json(book.clone(), runs.into())
        .expect("description");

    let base = vault
        .files()
        .files()
        .into_iter()
        .find(|(path, _)| path.ends_with(".base"))
        .map(|(_, text)| text)
        .expect("the book has its .base file");
    assert!(base.contains("Read **slowly**"), "{base}");

    // A second library opened on the same files reads the styles back.
    let cache = std::env::temp_dir().join(format!("pinkha-ffi-cache-{}", Uuid::new_v4()));
    let reopened = PinkhaApi::open_vault(
        vault.host.clone(),
        ":memory:".to_string(),
        cache.to_string_lossy().into_owned(),
    )
    .expect("reopen");
    let json = reopened.get_book_json(book).expect("book");
    let _ = std::fs::remove_dir_all(&cache);
    let read: serde_json::Value = serde_json::from_str(&json).expect("json");
    assert_eq!(
        read["description"],
        serde_json::json!([
            {"content": "Read ", "styles": []},
            {"content": "slowly", "styles": ["Bold"]}
        ])
    );
}

#[test]
fn an_edit_made_elsewhere_reaches_the_app_and_its_editor() {
    let vault = Vault::open();
    let api = &vault.api;
    let pain = api.create_leaf("Pain".into()).expect("leaf");
    api.add_block(pain.clone(), text_block("Farine."))
        .expect("block");
    // The editor opens it.
    let served = api.get_leaf_json(pain.clone()).expect("open");
    assert!(served.contains("Farine."));

    // Obsidian adds a line on the Mac.
    let path = vault.path_of("Pain");
    let text = vault.files().read(&path).expect("text");
    vault
        .files()
        .write_externally(&path, &format!("{text}\nAjouté sur le Mac.\n"))
        .expect("edit");
    assert_eq!(
        api.refresh_vault(None).expect("refresh"),
        vec![pain.clone()]
    );

    // The editor, still on what it was served, edits: a conflict, typed.
    let refused = api
        .update_leaf_title(pain.clone(), "Pain de campagne".into())
        .unwrap_err();
    assert!(
        matches!(&refused, PinkhaError::Conflict { id } if *id == pain),
        "{refused:?}"
    );
    // « Keep both » the editor's version; then reload and carry on.
    let copy = api
        .keep_both_leaf(served, "conflict, iPhone".into())
        .expect("keep both");
    assert_ne!(copy, pain);
    let fresh = api.get_leaf_json(pain.clone()).expect("reload");
    assert!(fresh.contains("Ajouté sur le Mac."));
    api.update_leaf_title(pain, "Pain de campagne".into())
        .expect("edit from the fresh text");
    assert!(
        vault
            .files()
            .files()
            .keys()
            .any(|p| p.ends_with("Pain (conflict, iPhone).md"))
    );
}

#[test]
fn placeholders_and_conflict_versions_are_named_to_the_app() {
    let vault = Vault::open();
    let api = &vault.api;
    let pain = api.create_leaf("Pain".into()).expect("leaf");
    let path = vault.path_of("Pain");

    vault.files().set_download(&path, Download::NotDownloaded);
    api.refresh_vault(Some(vec![path.clone()]))
        .expect("refresh one file");
    assert_eq!(
        api.vault_unavailable_leaves().expect("unavailable"),
        vec![pain.clone()]
    );
    assert_eq!(
        api.vault_census().expect("census").live_leaves,
        1,
        "a placeholder is there"
    );
    let refused = api.get_leaf_json(pain.clone()).unwrap_err();
    assert!(
        matches!(&refused, PinkhaError::NotDownloaded { path: p } if *p == path),
        "{refused:?}"
    );

    vault.files().set_download(&path, Download::Local);
    vault.files().set_conflicts(&path, true);
    api.refresh_vault(None).expect("refresh");
    assert!(api.vault_unavailable_leaves().expect("none").is_empty());
    assert_eq!(
        api.vault_conflicted_leaves().expect("conflicts"),
        vec![pain.clone()]
    );
    // The host finds the conflict versions through the leaf's path (S4).
    assert_eq!(
        api.vault_leaf_path(pain.clone()).expect("path"),
        Some(path.clone())
    );
    assert_eq!(
        api.vault_leaf_path(Uuid::new_v4().to_string())
            .expect("unknown"),
        None
    );
    let other = vault.files().read(&path).expect("text") + "\nL'autre version.\n";
    let copy = api
        .keep_version_copy(pain, other, "conflict, Mac".into())
        .expect("copy");
    assert!(
        api.get_leaf_json(copy)
            .expect("copy")
            .contains("L'autre version.")
    );
    api.rebuild_vault_index().expect("rebuild");
    assert_eq!(api.list_leaves().expect("list").len(), 2);
}

#[test]
fn a_vault_refuses_what_only_the_classic_library_does() {
    let vault = Vault::open();
    let api = &vault.api;
    let dir = std::env::temp_dir().join(format!("pinkha-ffi-refuse-{}", Uuid::new_v4()));
    let dir = dir.to_string_lossy().into_owned();
    let classic_only = [
        api.export_library(format!("{dir}/x.db")).err(),
        api.snapshot_library(dir.clone(), 3).err(),
        api.library_census().err(),
        api.restore_library(format!("{dir}/x.db"), dir.clone())
            .err(),
        api.notion_already_imported(vec!["abc".into()]).err(),
        api.seed_demo_library().err(),
    ];
    for refused in classic_only {
        assert!(
            matches!(&refused, Some(PinkhaError::InvalidOperation { detail }) if detail.contains("classic")),
            "{refused:?}"
        );
    }
    assert!(!std::path::Path::new(&dir).exists(), "nothing written");
}

#[test]
fn the_classic_library_refuses_what_only_a_vault_does_and_is_otherwise_unchanged() {
    let api = PinkhaApi::new(":memory:".into()).expect("classic");
    assert!(!api.is_vault());
    let vault_only = [
        api.refresh_vault(None).err(),
        api.rebuild_vault_index().err(),
        api.vault_census().err(),
        api.vault_unavailable_leaves().err(),
        api.vault_conflicted_leaves().err(),
        api.vault_leaf_path(Uuid::new_v4().to_string()).err(),
        api.keep_both_leaf("{}".into(), "x".into()).err(),
        api.keep_version_copy(Uuid::new_v4().to_string(), String::new(), "x".into())
            .err(),
    ];
    for refused in vault_only {
        assert!(
            matches!(&refused, Some(PinkhaError::InvalidOperation { detail }) if detail.contains("vault only")),
            "{refused:?}"
        );
    }
    // The classic path, as before: create, read, census.
    let id = api.create_leaf("Pain".into()).expect("leaf");
    assert!(api.get_leaf_json(id).expect("json").contains("Pain"));
    assert_eq!(api.library_census().expect("census").live_leaves, 1);
}

#[test]
fn bad_inputs_are_refused_at_the_boundary() {
    let vault = Vault::open();
    let api = &vault.api;
    assert!(api.keep_both_leaf("not json".into(), "x".into()).is_err());
    assert!(
        api.keep_version_copy("not a uuid".into(), String::new(), "x".into())
            .is_err()
    );
    let huge = "x".repeat(70 * 1024);
    assert!(api.keep_both_leaf("{}".into(), huge.clone()).is_err());
    assert!(api.refresh_vault(Some(vec![huge])).is_err());
    let host = Arc::new(LocalVaultFiles::new(MemoryFileSystem::new()));
    assert!(
        PinkhaApi::open_vault(host, "x".repeat(70 * 1024), "/tmp".into()).is_err(),
        "an index path that long is refused"
    );
}
