//! The Books tab's sort through the FFI: `list_books_sorted` and
//! `set_books_manual_order`, on the SQLite library and on a vault, each
//! reopened to prove the order lives on disk and not in memory.

use std::sync::Arc;

use pinkha::ffi::LocalVaultFiles;
use pinkha::infrastructure::vault::store::MemoryFileSystem;
use pinkha::{BookSortKeyFfi, PinkhaApi, PinkhaError};
use uuid::Uuid;

fn temp_db() -> String {
    std::env::temp_dir()
        .join(format!("pinkha-books-order-{}.db", Uuid::new_v4()))
        .to_string_lossy()
        .into_owned()
}

fn titles(api: &PinkhaApi, key: BookSortKeyFfi, ascending: bool) -> Vec<String> {
    api.list_books_sorted(key, ascending)
        .expect("sorted")
        .into_iter()
        .map(|m| m.title_plain)
        .collect()
}

#[test]
fn the_manual_order_survives_a_reopen() {
    let path = temp_db();
    {
        let api = PinkhaApi::new(path.clone()).expect("open");
        let a = api.create_book("Alpha".into()).expect("book");
        let b = api.create_book("Beta".into()).expect("book");
        let c = api.create_book("Gamma".into()).expect("book");
        api.set_books_manual_order(vec![c, a, b]).expect("order");
    }
    let api = PinkhaApi::new(path).expect("reopen");
    assert_eq!(
        titles(&api, BookSortKeyFfi::Manual, true),
        ["Gamma", "Alpha", "Beta"]
    );
    // Manual ignores the direction.
    assert_eq!(
        titles(&api, BookSortKeyFfi::Manual, false),
        ["Gamma", "Alpha", "Beta"]
    );
    let metas = api.list_books().expect("list");
    let gamma = metas
        .iter()
        .find(|m| m.title_plain == "Gamma")
        .expect("gamma");
    assert_eq!(gamma.manual_order, Some(0));
}

#[test]
fn a_book_created_after_the_arrangement_comes_last() {
    let api = PinkhaApi::new(":memory:".into()).expect("open");
    let a = api.create_book("Alpha".into()).expect("book");
    let b = api.create_book("Beta".into()).expect("book");
    api.set_books_manual_order(vec![b, a]).expect("order");
    api.create_book("Nouveau".into()).expect("book");
    assert_eq!(
        titles(&api, BookSortKeyFfi::Manual, true),
        ["Beta", "Alpha", "Nouveau"]
    );
}

#[test]
fn the_name_sort_ignores_case_and_accents_after_a_reopen() {
    let path = temp_db();
    {
        let api = PinkhaApi::new(path.clone()).expect("open");
        for name in ["zèbre", "Été", "abricot", "Avion"] {
            api.create_book(name.into()).expect("book");
        }
    }
    let api = PinkhaApi::new(path).expect("reopen");
    assert_eq!(
        titles(&api, BookSortKeyFfi::Name, true),
        ["abricot", "Avion", "Été", "zèbre"]
    );
    assert_eq!(
        titles(&api, BookSortKeyFfi::Name, false),
        ["zèbre", "Été", "Avion", "abricot"]
    );
}

#[test]
fn the_published_sort_follows_the_latest_row() {
    let api = PinkhaApi::new(":memory:".into()).expect("open");
    let old = api.create_book("Ancien".into()).expect("book");
    let recent = api.create_book("Récent".into()).expect("book");
    // « Ancien » was created first but published last.
    let entry_id = api.add_entry(old.clone(), "{}".into()).expect("entry");
    api.update_entry_published_at(old.clone(), entry_id, "2099-01-01T00:00:00Z".into())
        .expect("publish");
    assert_eq!(
        titles(&api, BookSortKeyFfi::Published, false),
        ["Ancien", "Récent"]
    );
    assert_eq!(
        titles(&api, BookSortKeyFfi::Created, false),
        ["Récent", "Ancien"]
    );
    let metas = api.list_books().expect("list");
    let meta = |id: &str| metas.iter().find(|m| m.id == id).expect("listed").clone();
    assert_eq!(meta(&old).published_at, "2099-01-01T00:00:00Z");
    let r = meta(&recent);
    assert_eq!(r.published_at, r.created_at, "no row: follows its creation");
}

#[test]
fn a_malformed_id_is_refused() {
    let api = PinkhaApi::new(":memory:".into()).expect("open");
    assert!(matches!(
        api.set_books_manual_order(vec!["pas un uuid".into()]),
        Err(PinkhaError::InvalidOperation { .. })
    ));
}

#[test]
fn on_a_vault_the_manual_order_lives_in_the_base_files() {
    let host = Arc::new(LocalVaultFiles::new(MemoryFileSystem::new()));
    let cache = std::env::temp_dir().join(format!("pinkha-books-order-{}", Uuid::new_v4()));
    let open = || {
        PinkhaApi::open_vault(
            host.clone(),
            ":memory:".to_string(),
            cache.to_string_lossy().into_owned(),
        )
        .expect("open_vault")
    };
    {
        let api = open();
        let a = api.create_book("Alpha".into()).expect("book");
        let b = api.create_book("Beta".into()).expect("book");
        api.set_books_manual_order(vec![b, a]).expect("order");
    }
    let base = host
        .inner()
        .files()
        .into_iter()
        .find(|(p, _)| p.ends_with("Beta.base"))
        .map(|(_, text)| text)
        .expect("Beta.base");
    assert!(base.contains("order: 0"), "{base}");
    // A fresh index has nothing but the files to go on.
    let api = open();
    assert_eq!(
        titles(&api, BookSortKeyFfi::Manual, true),
        ["Beta", "Alpha"]
    );
    let _ = std::fs::remove_dir_all(&cache);
}

#[test]
fn an_arrangement_made_by_hand_orders_the_library() {
    let api = PinkhaApi::new(temp_db()).expect("open");
    let item = |n: u128| pinkha::LibraryOrderItemFfi {
        id: Uuid::from_u128(n).to_string(),
        title: String::new(),
        created_at: format!("2026-01-0{n}T00:00:00Z"),
        updated_at: String::new(),
        published_at: String::new(),
        manual_order: None,
    };
    let id = |n: u128| Uuid::from_u128(n).to_string();
    let arrangement = api
        .rearrange_library_items(vec![], vec![id(2), id(1)])
        .expect("rearrange");
    let order = api
        .arrange_library_items(vec![item(1), item(2), item(3)], arrangement)
        .expect("arrange");
    assert_eq!(order, [id(3), id(2), id(1)], "a new leaf comes first");
    assert!(matches!(
        api.arrange_library_items(vec![item(1)], vec!["not an id".into()]),
        Err(PinkhaError::InvalidOperation { .. })
    ));
}
