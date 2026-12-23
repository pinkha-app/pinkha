//! End to end: one long-running server, and the vault edited on disk behind
//! its back — as Obsidian, the app or iCloud do. Each edit is visible at the
//! next call, without restarting anything.

mod support;

use serde_json::json;
use support::{LEVAIN, McpClient, RECETTES, TempDir, titles};

#[test]
fn an_edit_on_disk_is_visible_at_the_next_call() {
    let vault = TempDir::sample_vault();
    let mut mcp = McpClient::start(vault.path(), &[]);
    let before = mcp.ok("read_leaf", json!({ "id": LEVAIN }));
    let none = mcp.ok("search", json!({ "query": "seigle" }));
    assert!(
        none["leaves_by_content"]
            .as_array()
            .expect("hits")
            .is_empty()
    );

    // Obsidian adds a line to the leaf.
    let path = vault.path().join("Recettes/Pain/Levain.md");
    let edited = format!(
        "{}\nNourri à la farine de seigle.\n",
        before["markdown"].as_str().expect("text")
    );
    std::fs::write(&path, &edited).expect("edit");

    let after = mcp.ok("read_leaf", json!({ "id": LEVAIN }));
    assert_eq!(after["markdown"], json!(edited));
    assert_ne!(after["fingerprint"], before["fingerprint"]);
    let found = mcp.ok("search", json!({ "query": "seigle" }));
    assert_eq!(found["leaves_by_content"][0]["leaf"]["id"], LEVAIN);
    assert!(mcp.shut_down().success());
}

#[test]
fn a_file_added_or_moved_on_disk_is_listed_at_the_next_call() {
    let vault = TempDir::sample_vault();
    let mut mcp = McpClient::start(vault.path(), &[]);
    let shelf = mcp.ok("list_leaves", json!({ "shelf_id": RECETTES }));
    assert!(!titles(&shelf["leaves"]).contains(&"Fougasse".to_string()));

    // A note created in Obsidian: no id, no frontmatter.
    std::fs::write(
        vault.path().join("Recettes/Fougasse.md"),
        "Aux olives, cuite au four à bois.\n",
    )
    .expect("new file");
    let shelf = mcp.ok("list_leaves", json!({ "shelf_id": RECETTES }));
    assert!(titles(&shelf["leaves"]).contains(&"Fougasse".to_string()));
    let found = mcp.ok("search", json!({ "query": "four à bois" }));
    let hit = &found["leaves_by_content"][0]["leaf"];
    assert_eq!(hit["title"], "Fougasse");
    let read = mcp.ok("read_leaf", json!({ "id": hit["id"] }));
    assert_eq!(read["markdown"], "Aux olives, cuite au four à bois.\n");

    // Moved to the root in Finder: same id, found at its new place.
    std::fs::rename(
        vault.path().join("Recettes/Pain/Levain.md"),
        vault.path().join("Levain.md"),
    )
    .expect("move");
    let moved = mcp.ok("read_leaf", json!({ "id": LEVAIN }));
    assert_eq!(moved["path"], "Levain.md");
    assert!(mcp.shut_down().success());
}
