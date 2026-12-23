//! The real binary over stdio, against a copy of the sample vault: every
//! tool through real JSON-RPC, in both protocol eras.

mod support;

use serde_json::json;
use support::{LECTURES, LEVAIN, McpClient, RECETTES, TempDir, titles};

const READ_TOOLS: [&str; 7] = [
    "list_books",
    "list_leaves",
    "list_shelves",
    "query_book",
    "read_leaf",
    "recent_leaves",
    "search",
];

#[test]
fn a_read_only_server_lists_only_the_read_tools_annotated_read_only() {
    let vault = TempDir::sample_vault();
    let mut mcp = McpClient::start(vault.path(), &[]);
    let listed = mcp.request("tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().expect("tools");
    let mut names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    names.sort();
    assert_eq!(names, READ_TOOLS);
    for tool in tools {
        assert_eq!(tool["annotations"]["readOnlyHint"], json!(true), "{tool}");
        assert!(tool["description"].as_str().is_some_and(|d| !d.is_empty()));
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert_eq!(tool["outputSchema"]["type"], "object");
    }
    assert!(mcp.shut_down().success());
}

#[test]
fn every_read_tool_answers_through_json_rpc() {
    let vault = TempDir::sample_vault();
    let mut mcp = McpClient::start(vault.path(), &[]);

    let found = mcp.ok("search", json!({ "query": "levain" }));
    assert_eq!(titles(&found["leaves_by_title"]), ["Levain"]);
    assert_eq!(found["leaves_by_content"][0]["leaf"]["title"], "Pain");

    let shelves = mcp.ok("list_shelves", json!({}));
    assert!(
        shelves["shelves"]
            .as_array()
            .expect("shelves")
            .iter()
            .any(|s| s["id"] == RECETTES)
    );

    let books = mcp.ok("list_books", json!({}));
    let mut book_titles = titles(&books["books"]);
    book_titles.sort();
    assert_eq!(book_titles, ["Auteurs", "Lectures"]);

    let root = mcp.ok("list_leaves", json!({ "limit": 500 }));
    assert!(titles(&root["leaves"]).contains(&"Tous les blocs".to_string()));
    let shelf = mcp.ok("list_leaves", json!({ "shelf_id": RECETTES }));
    assert!(titles(&shelf["leaves"]).contains(&"Pain".to_string()));

    let recent = mcp.ok("recent_leaves", json!({ "limit": 3 }));
    assert_eq!(recent["leaves"].as_array().expect("leaves").len(), 3);

    let leaf = mcp.ok("read_leaf", json!({ "id": LEVAIN }));
    let on_disk =
        std::fs::read_to_string(vault.path().join("Recettes/Pain/Levain.md")).expect("file");
    assert_eq!(leaf["markdown"], json!(on_disk));
    assert_eq!(leaf["fingerprint"].as_str().map(str::len), Some(64));

    let rows = mcp.ok("query_book", json!({ "book_id": LECTURES }));
    assert_eq!(rows["total"], 3);
    assert!(
        rows["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .any(|r| r["values"]["Titre"] == "Dune"
                && r["values"]["Auteur"][0]["title"] == "Frank Herbert")
    );
    assert!(mcp.shut_down().success());
}

#[test]
fn tool_failures_are_tool_errors_the_model_can_read() {
    let vault = TempDir::sample_vault();
    let mut mcp = McpClient::start(vault.path(), &[]);
    let (_, is_error, text) = mcp.call("read_leaf", json!({ "id": "not-a-uuid" }));
    assert!(is_error);
    assert!(text.contains("not an id"), "{text}");
    let (_, is_error, text) = mcp.call("search", json!({ "query": " " }));
    assert!(is_error, "{text}");
    // A tool that does not exist here is a protocol error, as the spec says.
    let response = mcp.request(
        "tools/call",
        json!({ "name": "append_to_leaf", "arguments": { "id": LEVAIN, "markdown": "x", "fingerprint": "y" } }),
    );
    assert!(response.get("error").is_some(), "{response}");
}

#[test]
fn a_read_only_server_writes_nothing_in_the_vault() {
    let vault = TempDir::sample_vault();
    let before = snapshot(vault.path());
    let mut mcp = McpClient::start(vault.path(), &[]);
    mcp.ok("search", json!({ "query": "option" }));
    mcp.ok("list_leaves", json!({}));
    mcp.ok("read_leaf", json!({ "id": LEVAIN }));
    mcp.ok("query_book", json!({ "book_id": LECTURES }));
    assert!(mcp.shut_down().success());
    assert_eq!(snapshot(vault.path()), before);
}

#[test]
fn with_allow_writes_create_and_append_go_through_the_guards() {
    let vault = TempDir::sample_vault();
    let mut mcp = McpClient::start(vault.path(), &["--allow-writes"]);
    let names = mcp.tool_names();
    assert!(names.contains(&"create_leaf".to_string()));
    assert!(names.contains(&"append_to_leaf".to_string()));

    let created = mcp.ok(
        "create_leaf",
        json!({ "title": "Brioche", "shelf_id": RECETTES, "markdown": "- beurre\n- œufs" }),
    );
    let path = created["path"].as_str().expect("path");
    assert!(path.starts_with("Recettes/"));
    let text = std::fs::read_to_string(vault.path().join(path)).expect("file");
    assert!(text.contains("- beurre\n- œufs"), "{text}");

    let read = mcp.ok("read_leaf", json!({ "id": LEVAIN }));
    let appended = mcp.ok(
        "append_to_leaf",
        json!({ "id": LEVAIN, "markdown": "Ajouté par Claude.", "fingerprint": read["fingerprint"] }),
    );
    assert_ne!(appended["fingerprint"], read["fingerprint"]);
    let levain = vault.path().join("Recettes/Pain/Levain.md");
    assert!(
        std::fs::read_to_string(&levain)
            .expect("file")
            .contains("Ajouté par Claude.")
    );

    // The old fingerprint no longer matches the file: refused, unchanged.
    let before = std::fs::read(&levain).expect("file");
    let (_, is_error, text) = mcp.call(
        "append_to_leaf",
        json!({ "id": LEVAIN, "markdown": "Again.", "fingerprint": read["fingerprint"] }),
    );
    assert!(is_error);
    assert!(text.contains("changed since it was read"), "{text}");
    assert_eq!(std::fs::read(&levain).expect("file"), before);
    assert!(mcp.shut_down().success());
}

#[test]
fn the_stateless_revision_is_served_too() {
    let vault = TempDir::sample_vault();
    let mut mcp = McpClient::spawn(vault.path(), &[]);
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    let discovered = mcp.request("server/discover", json!({ "_meta": meta }));
    assert!(discovered.get("result").is_some(), "{discovered}");
    let called = mcp.request(
        "tools/call",
        json!({ "_meta": meta, "name": "list_books", "arguments": {} }),
    );
    let books = called["result"]["structuredContent"]["books"]
        .as_array()
        .expect("books");
    assert_eq!(books.len(), 2, "{called}");
}

#[test]
fn bad_arguments_stop_the_binary_with_usage() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_pinkha-mcp"))
        .arg("/no/such/vault/anywhere")
        .output()
        .expect("run");
    assert_eq!(output.status.code(), Some(2));
    assert!(
        output.stdout.is_empty(),
        "nothing on stdout but MCP messages"
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("usage: pinkha-mcp"));
    let help = std::process::Command::new(env!("CARGO_BIN_EXE_pinkha-mcp"))
        .arg("--help")
        .output()
        .expect("run");
    assert!(help.status.success());
}

fn snapshot(root: &std::path::Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    fn walk(
        dir: &std::path::Path,
        root: &std::path::Path,
        out: &mut std::collections::BTreeMap<String, Vec<u8>>,
    ) {
        for entry in std::fs::read_dir(dir).expect("dir").flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                let key = path.strip_prefix(root).expect("inside");
                out.insert(
                    key.to_string_lossy().into_owned(),
                    std::fs::read(&path).expect("file"),
                );
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(root, root, &mut out);
    out
}
