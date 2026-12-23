//! Filing an existing leaf into a book keeps the leaf's own dates: a leaf
//! written in March and filed in December still sorts as March.

use std::collections::HashMap;

use pinkha::application::book_use_cases;
use pinkha::application::use_cases;
use pinkha::infrastructure::no_op_unit_of_work::NoOpUnitOfWork;
use pinkha::infrastructure::sqlite_book_store::SqliteBookStore;
use pinkha::infrastructure::sqlite_leaf_store::SqliteLeafStore;
use pinkha::infrastructure::sqlite_shelf_store::SqliteShelfStore;
use uuid::Uuid;

struct Library {
    leaves: SqliteLeafStore,
    books: SqliteBookStore,
    shelves: SqliteShelfStore,
}

fn library() -> Library {
    let path = std::env::temp_dir().join(format!("pinkha-attach-{}.db", Uuid::new_v4()));
    let path = path.to_str().expect("utf-8 path");
    Library {
        leaves: SqliteLeafStore::new(path).expect("leaves"),
        books: SqliteBookStore::new(path).expect("books"),
        shelves: SqliteShelfStore::new(path).expect("shelves"),
    }
}

const MARCH: &str = "2026-03-02T09:00:00+00:00";

#[test]
fn a_filed_leaf_keeps_its_creation_date() {
    let lib = library();
    let uow = NoOpUnitOfWork::new(&lib.leaves, &lib.books, &lib.shelves);
    let leaf = use_cases::create_leaf_with_created_at(&uow, "Written in March", MARCH.into())
        .expect("leaf");
    let book = book_use_cases::create_book(
        &uow,
        pinkha::domain::parser::parse_inline("Journal"),
        vec![],
    )
    .expect("book");

    let entry =
        use_cases::attach_leaf_to_book(&uow, book.id, leaf.id, HashMap::new()).expect("attach");

    assert_eq!(entry.created_at, MARCH, "not the moment it was filed");
    assert_eq!(entry.leaf_id, Some(leaf.id));
}

#[test]
fn a_filed_leaf_keeps_its_publish_date() {
    let lib = library();
    let uow = NoOpUnitOfWork::new(&lib.leaves, &lib.books, &lib.shelves);
    let leaf = use_cases::create_leaf_with_created_at(&uow, "Draft", MARCH.into()).expect("leaf");
    let published = "2026-04-10T12:00:00+00:00".to_string();
    use_cases::update_leaf_published_at(&uow, leaf.id, published.clone()).expect("publish date");
    let book = book_use_cases::create_book(
        &uow,
        pinkha::domain::parser::parse_inline("Journal"),
        vec![],
    )
    .expect("book");

    let entry =
        use_cases::attach_leaf_to_book(&uow, book.id, leaf.id, HashMap::new()).expect("attach");

    assert_eq!(entry.published_at, published);
    let stored = book_use_cases::get_book(&uow, book.id).expect("book");
    assert_eq!(
        stored.entries[0].published_at, published,
        "persisted, not only returned"
    );
}

/// The path the app takes: `PinkhaApi::attach_leaf_to_book`. It used to
/// stamp the row with the filing time and leave the publish date empty.
#[test]
fn the_ffi_files_a_leaf_with_its_publish_date() {
    use pinkha::ffi::PinkhaApi;
    let api = PinkhaApi::new(":memory:".to_string()).expect("api");
    let leaf = api.create_leaf("Written earlier".into()).expect("leaf");
    let published = "2026-04-10T12:00:00+00:00".to_string();
    api.update_leaf_published_at(leaf.clone(), published.clone())
        .expect("publish date");
    let book = api.create_book("Journal".into()).expect("book");

    api.attach_leaf_to_book(book.clone(), leaf, "{}".into())
        .expect("attach");

    let json: serde_json::Value =
        serde_json::from_str(&api.get_book_json(book).expect("book json")).expect("json");
    assert_eq!(
        json["entries"][0]["published_at"],
        serde_json::json!(published)
    );
}
