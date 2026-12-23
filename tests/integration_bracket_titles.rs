//! A title keeps every character typed (#543), through each way a title or a
//! text enters the library.

use pinkha::ffi::PinkhaApi;

const TYPED: &str = "Word [x] rest {10:30} snake_case ____ **open";

fn api() -> PinkhaApi {
    PinkhaApi::new(":memory:".into()).expect("api")
}

fn title(api: &PinkhaApi, leaf: &str) -> String {
    api.get_leaf_meta(leaf.into()).expect("meta").title_plain
}

#[test]
fn a_leaf_created_or_renamed_keeps_its_brackets() {
    let api = api();
    let leaf = api.create_leaf(TYPED.into()).expect("create");
    assert_eq!(title(&api, &leaf), TYPED);
    api.update_leaf_title(leaf.clone(), "[a] b".into())
        .expect("rename");
    assert_eq!(title(&api, &leaf), "[a] b");
    let hits = api.super_search("[a]".into()).expect("search");
    assert_eq!(hits.leaves_by_title.len(), 1, "found by its brackets");
}

#[test]
fn a_book_keeps_the_brackets_of_its_title_and_description() {
    let api = api();
    let book = api.create_book(TYPED.into()).expect("create");
    api.update_book_description(book.clone(), TYPED.into())
        .expect("describe");
    let json: serde_json::Value =
        serde_json::from_str(&api.get_book_json(book).expect("book")).expect("json");
    for field in ["title", "description"] {
        let text: String = json[field]
            .as_array()
            .expect("runs")
            .iter()
            .filter_map(|run| run["content"].as_str())
            .collect();
        assert_eq!(text, TYPED, "{field}");
    }
}

#[test]
fn a_row_and_its_leaf_keep_the_same_brackets() {
    let api = api();
    let book = api.create_book("Book".into()).expect("book");
    let column = "6f1c1b5e-0000-4000-8000-0000000000d1";
    api.add_property(
        book.clone(),
        format!(r#"{{"id":"{column}","name":"Name","type_":"Title"}}"#),
    )
    .expect("column");
    let leaf = api
        .create_leaf_in_book(book.clone(), TYPED.into(), "{}".into())
        .expect("leaf in book");
    assert_eq!(title(&api, &leaf), TYPED);

    let json: serde_json::Value =
        serde_json::from_str(&api.get_book_json(book.clone()).expect("book")).expect("json");
    let row = json["entries"][0]["id"].as_str().expect("row").to_string();
    let renamed = format!(r#"{{"{column}":{{"Title":[{{"content":"[b] c","styles":[]}}]}}}}"#);
    api.update_entry(book, row, renamed).expect("rename row");
    assert_eq!(title(&api, &leaf), "[b] c");
}
