//! `leaf_book_context` through the FFI, on a real SQLite store: the book a
//! leaf pages through when it is opened from outside its book.

use pinkha::ffi::{LeafBookContextFfi, PinkhaApi};
use serde_json::{Value, json};
use std::thread::sleep;
use std::time::Duration;
use uuid::Uuid;

fn api() -> PinkhaApi {
    PinkhaApi::new(":memory:".to_string()).expect("in-memory api")
}

struct TestBook {
    id: String,
    rank: String,
    default_view: String,
}

/// A book with a Title column and a Number column, the way the app's book
/// screen shapes it.
fn book(api: &PinkhaApi, title: &str) -> TestBook {
    let id = api.create_book(title.into()).expect("create book");
    let name = Uuid::new_v4().to_string();
    let rank = Uuid::new_v4().to_string();
    for (pid, pname, ptype) in [(&name, "Name", "Title"), (&rank, "Rank", "Number")] {
        let property = json!({ "id": pid, "name": pname, "type_": ptype }).to_string();
        api.add_property(id.clone(), property)
            .expect("add property");
    }
    let book: Value =
        serde_json::from_str(&api.get_book_json(id.clone()).expect("book json")).expect("json");
    let default_view = book["views"][0]["id"]
        .as_str()
        .expect("Book::new has a List view")
        .to_string();
    TestBook {
        id,
        rank,
        default_view,
    }
}

/// A row and its leaf, with `rank` in the Number column.
fn leaf(api: &PinkhaApi, book: &TestBook, title: &str, rank: f64) -> String {
    let values = json!({ &book.rank: { "Number": rank } }).to_string();
    api.create_leaf_in_book(book.id.clone(), title.into(), values)
        .expect("leaf in book")
}

fn context(api: &PinkhaApi, leaf_id: &str) -> LeafBookContextFfi {
    api.leaf_book_context(leaf_id.into())
        .expect("context call")
        .expect("bound leaf")
}

fn titles(context: &LeafBookContextFfi) -> Vec<&str> {
    context.stops.iter().map(|s| s.title.as_str()).collect()
}

#[test]
fn a_leaf_opened_from_outside_pages_in_the_default_view_order() {
    let a = api();
    let journal = book(&a, "Journal");
    let low = leaf(&a, &journal, "Low", 1.0);
    let high = leaf(&a, &journal, "High", 3.0);
    let middle = leaf(&a, &journal, "Middle", 2.0);

    let unsorted = context(&a, &middle);
    assert_eq!(titles(&unsorted), ["Low", "High", "Middle"]);
    assert_eq!(unsorted.index, 2);
    assert_eq!(unsorted.book_id, journal.id);

    a.set_view_sort(
        journal.id.clone(),
        journal.default_view.clone(),
        Some(journal.rank.clone()),
        false,
    )
    .expect("sort");
    let sorted = context(&a, &middle);
    assert_eq!(titles(&sorted), ["High", "Middle", "Low"]);
    assert_eq!(sorted.index, 1);
    let ids: Vec<&str> = sorted.stops.iter().map(|s| s.leaf_id.as_str()).collect();
    assert_eq!(ids, [high.as_str(), middle.as_str(), low.as_str()]);
}

#[test]
fn a_filtered_default_view_pages_through_what_it_shows() {
    let a = api();
    let journal = book(&a, "Journal");
    let kept = leaf(&a, &journal, "Kept", 1.0);
    let hidden = leaf(&a, &journal, "Hidden", 2.0);
    leaf(&a, &journal, "Kept too", 3.0);

    let book: Value =
        serde_json::from_str(&a.get_book_json(journal.id.clone()).expect("json")).expect("parse");
    let name = book["properties"]
        .as_array()
        .and_then(|ps| ps.iter().find(|p| p["type_"] == "Title"))
        .and_then(|p| p["id"].as_str())
        .expect("title column")
        .to_string();
    let filters = json!([{ "property_id": name, "condition": { "Contains": "Kept" } }]);
    a.update_view(
        journal.id.clone(),
        journal.default_view.clone(),
        filters.to_string(),
        "[]".into(),
    )
    .expect("filter");

    assert_eq!(titles(&context(&a, &kept)), ["Kept", "Kept too"]);
    // Filtered out of the view yet opened anyway (from the Library, say):
    // it still pages, through the same view without its filter.
    let unfiltered = context(&a, &hidden);
    assert_eq!(titles(&unfiltered), ["Kept", "Hidden", "Kept too"]);
    assert_eq!(unfiltered.index, 1);
}

#[test]
fn a_leaf_in_two_books_pages_through_the_oldest_book() {
    let a = api();
    let older = book(&a, "Older");
    sleep(Duration::from_millis(20));
    let younger = book(&a, "Younger");

    // Bound to the younger book first: binding order must not decide.
    leaf(&a, &younger, "Younger first", 0.0);
    let shared = leaf(&a, &younger, "Shared", 1.0);
    leaf(&a, &older, "Older first", 0.0);
    // Binding moves a leaf (#542); a second row naming it is older data.
    let link = uuid::Uuid::new_v4().to_string();
    a.add_property(
        older.id.clone(),
        json!({ "id": link, "name": "__pinkha_page__", "type_": "Text" }).to_string(),
    )
    .expect("page link column");
    a.add_entry(
        older.id.clone(),
        json!({ &older.rank: { "Number": 1.0 }, link: { "Text": shared } }).to_string(),
    )
    .expect("second row");
    let holders = a.books_of_leaf(shared.clone()).expect("books");
    assert_eq!(holders.len(), 2, "both are named");

    let ctx = context(&a, &shared);
    assert_eq!(ctx.book_id, older.id);
    assert_eq!(ctx.index, 1);
    assert_eq!(ctx.stops.len(), 2);
    assert_eq!(ctx.stops[0].title, "Older first");

    // Composting the older book hands the leaf to the other one.
    a.delete_book(older.id.clone()).expect("compost");
    assert_eq!(context(&a, &shared).book_id, younger.id);
}

#[test]
fn an_unbound_leaf_has_no_book() {
    let a = api();
    let journal = book(&a, "Journal");
    leaf(&a, &journal, "Bound", 1.0);
    let loose = a.create_leaf("Loose".into()).expect("loose leaf");
    assert!(a.leaf_book_context(loose).expect("call").is_none());
}

#[test]
fn a_removed_row_unbinds_the_leaf() {
    let a = api();
    let journal = book(&a, "Journal");
    let only = leaf(&a, &journal, "Only", 1.0);
    let book: Value =
        serde_json::from_str(&a.get_book_json(journal.id.clone()).expect("json")).expect("parse");
    let entry = book["entries"][0]["id"]
        .as_str()
        .expect("one row")
        .to_string();
    a.delete_entry(journal.id.clone(), entry)
        .expect("delete row");
    assert!(a.leaf_book_context(only).expect("call").is_none());
}

#[test]
fn the_order_follows_the_view_the_book_was_left_on_and_its_live_sort() {
    let a = api();
    let journal = book(&a, "Journal");
    leaf(&a, &journal, "Low", 1.0);
    let middle = leaf(&a, &journal, "Middle", 2.0);
    leaf(&a, &journal, "High", 3.0);
    assert_eq!(titles(&context(&a, &middle)), ["Low", "Middle", "High"]);

    // The reader switches the book to a Table sorted by rank, descending.
    let table = json!({
        "id": Uuid::new_v4().to_string(), "name": "Table", "type_": "Table",
        "filters": [], "sorts": []
    });
    let table = a
        .add_view(journal.id.clone(), table.to_string())
        .expect("table");
    a.set_view_sort(
        journal.id.clone(),
        table.clone(),
        Some(journal.rank.clone()),
        false,
    )
    .expect("sort");
    a.set_active_view(journal.id.clone(), table.clone())
        .expect("active view");
    assert_eq!(titles(&context(&a, &middle)), ["High", "Middle", "Low"]);

    // Re-sorted in the book: the next opening follows, nothing is cached.
    a.set_view_sort(
        journal.id.clone(),
        table.clone(),
        Some(journal.rank.clone()),
        true,
    )
    .expect("resort");
    assert_eq!(titles(&context(&a, &middle)), ["Low", "Middle", "High"]);

    // The view deleted: back to the default List view.
    a.set_view_sort(
        journal.id.clone(),
        journal.default_view.clone(),
        Some(journal.rank.clone()),
        false,
    )
    .expect("list sort");
    a.delete_view(journal.id.clone(), table)
        .expect("delete view");
    assert_eq!(titles(&context(&a, &middle)), ["High", "Middle", "Low"]);
}

#[test]
fn the_active_view_must_belong_to_the_book() {
    let a = api();
    let journal = book(&a, "Journal");
    assert!(
        a.set_active_view(journal.id.clone(), Uuid::new_v4().to_string())
            .is_err()
    );
    a.set_active_view(journal.id.clone(), journal.default_view.clone())
        .expect("its own view");
    let book: Value =
        serde_json::from_str(&a.get_book_json(journal.id).expect("json")).expect("parse");
    assert_eq!(book["active_view_id"], journal.default_view.as_str());
}

#[test]
fn a_malformed_id_is_refused() {
    assert!(api().leaf_book_context("not-a-uuid".into()).is_err());
}
