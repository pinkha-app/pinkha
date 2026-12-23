//! Tables through the FFI, on both kinds of library: edited, saved, shared,
//! searched, pasted and copied.

use std::path::PathBuf;

use pinkha::ffi::{
    ColumnAlignmentFfi, PinkhaApi, TableEditFfi, content_markdown, edit_table, table_from_header,
};
use serde_json::{Value, json};
use uuid::Uuid;

fn api() -> PinkhaApi {
    PinkhaApi::new(":memory:".to_string()).expect("library")
}

fn cell(text: &str) -> Value {
    if text.is_empty() {
        json!([])
    } else {
        json!([{ "content": text, "styles": [] }])
    }
}

fn table(rows: &[&[&str]]) -> Value {
    let rows: Vec<Vec<Value>> = rows
        .iter()
        .map(|row| row.iter().map(|c| cell(c)).collect())
        .collect();
    json!({ "alignments": vec!["Natural"; rows[0].len()], "rows": rows })
}

fn blocks(api: &PinkhaApi, leaf: &str) -> Value {
    let json = api.get_leaf_json(leaf.to_string()).expect("leaf");
    serde_json::from_str::<Value>(&json).expect("json")["blocks"].take()
}

fn leaf_with(api: &PinkhaApi, content: Value) -> (String, String) {
    let leaf = api.create_leaf("Garden".into()).expect("leaf");
    let block = api
        .add_block(leaf.clone(), content.to_string())
        .expect("block");
    (leaf, block)
}

#[test]
fn a_table_is_edited_saved_found_and_shared() {
    let api = api();
    let before = table(&[&["Plant", "Height"], &["Mint", "30 | cm"]]);
    let edited = edit_table(before.to_string(), TableEditFfi::InsertRow { at: 2 })
        .expect("edit")
        .expect("a row fits");
    let aligned = edit_table(
        edited,
        TableEditFfi::AlignColumn {
            column: 1,
            alignment: ColumnAlignmentFfi::Right,
        },
    )
    .expect("edit")
    .expect("a new alignment");
    let stored: Value = serde_json::from_str(&aligned).expect("json");
    assert_eq!(stored["rows"].as_array().map(Vec::len), Some(3));

    let (leaf, _) = leaf_with(&api, json!({ "Table": stored }));
    assert_eq!(blocks(&api, &leaf)[0]["content"]["Table"], stored);
    let hits = api.super_search("mint".into()).expect("search");
    assert!(
        format!("{hits:?}").contains(&leaf),
        "a cell's text is found"
    );
    let markdown = api.export_leaf_markdown(leaf.clone()).expect("markdown");
    assert!(
        markdown.contains("| Plant | Height |\n| --- | --: |\n| Mint | 30 \\| cm |\n|  |  |"),
        "{markdown}"
    );

    let folder: PathBuf = std::env::temp_dir().join(format!("pinkha-table-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&folder).expect("folder");
    let path = |name: &str| folder.join(name).to_string_lossy().to_string();
    api.export_leaf_bundle(leaf, path("t.pinkha"), path(""), path(""))
        .expect("export");
    let bundle: Value =
        serde_json::from_slice(&std::fs::read(path("t.pinkha")).expect("file")).expect("json");
    assert_eq!(bundle["version"], 4, "an older app must say it is too old");
    let copy = api
        .import_leaf_bundle(path("t.pinkha"), path(""), path(""))
        .expect("import");
    assert_eq!(blocks(&api, &copy)[0]["content"]["Table"], stored);
}

#[test]
fn an_edit_that_does_not_fit_says_so_and_a_broken_table_is_refused() {
    let one = table(&[&["a"]]).to_string();
    assert!(matches!(
        edit_table(one, TableEditFfi::DeleteRow { at: 0 }),
        Ok(None)
    ));
    assert!(edit_table("7".into(), TableEditFfi::InsertRow { at: 0 }).is_err());
}

#[test]
fn a_pasted_table_replaces_an_empty_line_and_undoes() {
    let api = api();
    let (leaf, block) = leaf_with(&api, json!({ "Text": [] }));
    let before = blocks(&api, &leaf);
    let pasted = api
        .paste_markdown(
            leaf.clone(),
            block,
            "| a | b |\n|---|---|\n| 1 | `x` |\n".into(),
        )
        .expect("paste")
        .expect("a table");
    let after = blocks(&api, &leaf);
    assert_eq!(after.as_array().map(Vec::len), Some(1));
    assert_eq!(
        after[0]["content"]["Table"]["rows"][1][1][0]["styles"][0],
        "Code"
    );
    api.restore_blocks(leaf.clone(), pasted.previous_blocks_json)
        .expect("undo");
    assert_eq!(blocks(&api, &leaf), before);
}

#[test]
fn a_spreadsheet_becomes_a_table_and_prose_stays_text() {
    let api = api();
    let (leaf, block) = leaf_with(&api, json!({ "Text": cell("Garden:") }));
    let paste = |text: &str| {
        api.paste_markdown(leaf.clone(), block.clone(), text.into())
            .expect("paste")
    };
    for prose in [
        "a line",
        "two\nlines",
        "a #tag",
        "a\tb",
        "\tx\n\ty",
        "https://a.org",
    ] {
        assert!(paste(prose).is_none(), "{prose:?}");
    }
    assert!(paste("Plant\tHeight\r\nMint\t30\r\n").is_some());
    let after = blocks(&api, &leaf);
    assert_eq!(after[0]["content"]["Text"][0]["content"], "Garden:");
    let mut expected = table(&[&["Plant", "Height"], &["Mint", "30"]]);
    assert_eq!(after[1]["content"]["Table"], expected.take());
}

#[test]
fn a_copied_table_pastes_back_as_itself() {
    let api = api();
    let content = json!({ "Table": table(&[&["a|b", ""], &["line\nbreak", " x "]]) });
    let markdown = content_markdown(content.to_string()).expect("markdown");
    let (leaf, block) = leaf_with(&api, json!({ "Text": [] }));
    api.paste_markdown(leaf.clone(), block, markdown)
        .expect("paste")
        .expect("a table");
    assert_eq!(blocks(&api, &leaf)[0]["content"], content);
}

#[test]
fn a_line_between_bars_starts_a_table() {
    let start = |line: &str| table_from_header(line.into()).expect("read");
    let started: Value =
        serde_json::from_str(&start("| a | **b** |").expect("a table")).expect("json");
    assert_eq!(started["rows"].as_array().map(Vec::len), Some(2));
    assert_eq!(started["rows"][0][1][0]["styles"][0], "Bold");
    for line in ["a | b", "|", "||", "| |", "| a", "text"] {
        assert!(start(line).is_none(), "{line:?}");
    }
}
