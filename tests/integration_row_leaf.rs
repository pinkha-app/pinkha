//! #526: every row of a book names its leaf, however it was bound, on both
//! backends; and a « Published » sort settles same-day rows by creation.

use std::sync::Arc;

use pinkha::PinkhaApi;
use pinkha::ffi::LocalVaultFiles;
use pinkha::infrastructure::vault::store::MemoryFileSystem;
use serde_json::{Value, json};
use uuid::Uuid;

fn sqlite() -> PinkhaApi {
    PinkhaApi::new(":memory:".to_string()).expect("in-memory api")
}

struct Vault {
    api: PinkhaApi,
    cache: std::path::PathBuf,
}

impl Vault {
    fn open() -> Self {
        let host = Arc::new(LocalVaultFiles::new(MemoryFileSystem::new()));
        let cache = std::env::temp_dir().join(format!("pinkha-row-leaf-{}", Uuid::new_v4()));
        let api = PinkhaApi::open_vault(
            host,
            ":memory:".to_string(),
            cache.to_string_lossy().into_owned(),
        )
        .expect("open_vault");
        Self { api, cache }
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.cache);
    }
}

/// A book made in the app: a Title column, and no page-link column — the
/// one the book screen adds when it first opens a book.
fn app_book(api: &PinkhaApi, name: &str) -> String {
    let id = api.create_book(name.into()).expect("book");
    let title = json!({ "id": Uuid::new_v4().to_string(), "name": "Name", "type_": "Title" });
    api.add_property(id.clone(), title.to_string())
        .expect("title column");
    id
}

fn rows(json: &str) -> Vec<Value> {
    let value: Value = serde_json::from_str(json).expect("json");
    match value.get("entries") {
        Some(Value::Array(entries)) => entries.clone(),
        _ => value.as_array().cloned().unwrap_or_default(),
    }
}

fn default_view(api: &PinkhaApi, book: &str) -> String {
    let value: Value =
        serde_json::from_str(&api.get_book_json(book.into()).expect("book")).expect("json");
    value["views"][0]["id"]
        .as_str()
        .expect("a view")
        .to_string()
}

/// Every live row of `book` carries a `leaf_id`, in the book payload and in
/// the queried rows the book screen draws.
fn assert_every_row_names_its_leaf(api: &PinkhaApi, book: &str, expected: &[String]) {
    let from_book: Vec<String> = rows(&api.get_book_json(book.into()).expect("book"))
        .iter()
        .filter(|e| e["deleted_at"].is_null())
        .map(|e| e["leaf_id"].as_str().unwrap_or("").to_string())
        .collect();
    let view = default_view(api, book);
    let from_query: Vec<String> = rows(&api.query_book_json(book.into(), view).expect("query"))
        .iter()
        .map(|e| e["leaf_id"].as_str().unwrap_or("").to_string())
        .collect();
    for leaf in expected {
        assert!(from_book.contains(leaf), "book payload lacks {leaf}");
        assert!(from_query.contains(leaf), "queried rows lack {leaf}");
    }
    assert!(
        from_query.iter().all(|l| !l.is_empty()),
        "a row without leaf"
    );
}

fn bound_every_way(api: &PinkhaApi) {
    let book = app_book(api, "Mine");
    // « New leaf in book », on a book without a page-link column.
    let created = api
        .create_leaf_in_book(book.clone(), "Created".into(), "{}".into())
        .expect("create in book");
    // « Bind to book »: `leaf_id` only.
    let loose = api.create_leaf("Bound".into()).expect("loose leaf");
    api.attach_leaf_to_book(book.clone(), loose.clone(), "{}".into())
        .expect("bind");
    assert_every_row_names_its_leaf(api, &book, &[created.clone(), loose.clone()]);

    // The page turn reads the same rule.
    let context = api
        .leaf_book_context(loose)
        .expect("context")
        .expect("bound");
    assert_eq!(context.stops.len(), 2);
    assert_eq!(context.stops[0].leaf_id, created);
}

#[test]
fn rows_name_their_leaf_however_bound_on_sqlite() {
    bound_every_way(&sqlite());
}

#[test]
fn rows_name_their_leaf_however_bound_in_a_vault() {
    bound_every_way(&Vault::open().api);
}

#[test]
fn a_page_link_cell_alone_names_the_leaf() {
    let api = sqlite();
    let book = app_book(&api, "Legacy");
    let page = Uuid::new_v4().to_string();
    let column = json!({ "id": page, "name": "__pinkha_page__", "type_": "Text" });
    api.add_property(book.clone(), column.to_string())
        .expect("page column");
    let leaf = api.create_leaf("Old row".into()).expect("leaf");
    api.add_entry(book.clone(), json!({ &page: { "Text": leaf } }).to_string())
        .expect("row by cell only");
    assert_every_row_names_its_leaf(&api, &book, &[leaf]);
}

/// Three leaves created dawn, noon, dusk; filed dusk, dawn, noon; all
/// published the same bare day.
fn same_day_book(api: &PinkhaApi) -> (String, Vec<String>) {
    let book = app_book(api, "Journal");
    let names = ["Dawn", "Noon", "Dusk"];
    let leaves: Vec<String> = names
        .iter()
        .map(|n| {
            let id = api.create_leaf((*n).into()).expect("leaf");
            // Creation instants a few milliseconds apart, in this order.
            std::thread::sleep(std::time::Duration::from_millis(5));
            id
        })
        .collect();
    for i in [2, 0, 1] {
        let entry = api
            .attach_leaf_to_book(book.clone(), leaves[i].clone(), "{}".into())
            .expect("bind");
        api.update_entry_published_at(book.clone(), entry, "2026-12-15".into())
            .expect("publish date");
    }
    (book, leaves)
}

fn published_order(api: &PinkhaApi, book: &str, ascending: bool) -> Vec<String> {
    let view = default_view(api, book);
    api.set_view_date_sort(book.into(), view.clone(), "published".into(), ascending)
        .expect("sort");
    rows(&api.query_book_json(book.into(), view).expect("query"))
        .iter()
        .map(|e| e["leaf_id"].as_str().unwrap_or("").to_string())
        .collect()
}

#[test]
fn same_day_publications_follow_their_creation_on_sqlite() {
    let api = sqlite();
    let (book, leaves) = same_day_book(&api);
    let (dawn, noon, dusk) = (&leaves[0], &leaves[1], &leaves[2]);
    assert_eq!(
        published_order(&api, &book, true),
        [dawn.clone(), noon.clone(), dusk.clone()]
    );
    assert_eq!(
        published_order(&api, &book, false),
        [dusk.clone(), noon.clone(), dawn.clone()]
    );

    // The page turn follows the same order.
    let context = api
        .leaf_book_context(noon.clone())
        .expect("context")
        .expect("bound");
    let order: Vec<&str> = context.stops.iter().map(|s| s.leaf_id.as_str()).collect();
    assert_eq!(order, [dusk.as_str(), noon.as_str(), dawn.as_str()]);
}
