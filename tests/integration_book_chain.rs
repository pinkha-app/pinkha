//! Next and previous book through the FFI (#545), on the SQLite library and
//! on a vault: linking, and the page turn that crosses from one book to the
//! other.

use std::sync::Arc;

use pinkha::ffi::{BookCrossingFfi, LocalVaultFiles, PinkhaApi, PinkhaError};
use pinkha::infrastructure::vault::store::MemoryFileSystem;
use serde_json::{Value, json};
use uuid::Uuid;

type Host = Arc<LocalVaultFiles<MemoryFileSystem>>;

struct Vault {
    host: Host,
    cache: std::path::PathBuf,
}

impl Vault {
    fn new() -> Self {
        Self {
            host: Arc::new(LocalVaultFiles::new(MemoryFileSystem::new())),
            cache: std::env::temp_dir().join(format!("pinkha-chain-{}", Uuid::new_v4())),
        }
    }

    /// Each opening starts from an empty index: only the files remain.
    fn open(&self) -> PinkhaApi {
        PinkhaApi::open_vault(
            self.host.clone(),
            ":memory:".to_string(),
            self.cache.to_string_lossy().into_owned(),
        )
        .expect("open_vault")
    }

    fn base(&self, book: &str) -> String {
        self.host
            .inner()
            .files()
            .into_iter()
            .find(|(path, _)| path.ends_with(&format!("{book}.base")))
            .map(|(_, text)| text)
            .expect("the book's .base")
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.cache);
    }
}

fn on_both_backends(check: impl Fn(&PinkhaApi)) {
    check(&PinkhaApi::new(":memory:".to_string()).expect("sqlite"));
    check(&Vault::new().open());
}

struct TestBook {
    id: String,
    name: String,
    rank: String,
    view: String,
}

fn book(api: &PinkhaApi, title: &str) -> TestBook {
    let id = api.create_book(title.into()).expect("create book");
    let (name, rank) = (Uuid::new_v4().to_string(), Uuid::new_v4().to_string());
    for (column, label, kind) in [(&name, "Name", "Title"), (&rank, "Rank", "Number")] {
        let column = json!({ "id": column, "name": label, "type_": kind });
        api.add_property(id.clone(), column.to_string())
            .expect("column");
    }
    let json: Value =
        serde_json::from_str(&api.get_book_json(id.clone()).expect("json")).expect("parse");
    let view = json["views"][0]["id"].as_str().expect("a view").to_string();
    TestBook {
        id,
        name,
        rank,
        view,
    }
}

fn leaf(api: &PinkhaApi, book: &TestBook, title: &str, rank: f64) -> String {
    let values = json!({ &book.rank: { "Number": rank } }).to_string();
    api.create_leaf_in_book(book.id.clone(), title.into(), values)
        .expect("leaf in book")
}

/// A book of two leaves, « <title> first » and « <title> last ».
fn filled(api: &PinkhaApi, title: &str) -> (TestBook, String, String) {
    let book = book(api, title);
    let first = leaf(api, &book, &format!("{title} first"), 1.0);
    let last = leaf(api, &book, &format!("{title} last"), 2.0);
    sort_by_rank(api, &book, true);
    (book, first, last)
}

fn sort_by_rank(api: &PinkhaApi, book: &TestBook, ascending: bool) {
    let rank = Some(book.rank.clone());
    api.set_view_sort(book.id.clone(), book.view.clone(), rank, ascending)
        .expect("sort");
}

fn link(api: &PinkhaApi, first: &TestBook, second: &TestBook) {
    api.link_books(first.id.clone(), second.id.clone())
        .expect("link");
}

/// (book title, leaf title) of a crossing.
fn seen(crossing: Option<BookCrossingFfi>) -> Option<(String, String)> {
    crossing.map(|c| (c.book_title, c.stop.title))
}

fn past_the_end(api: &PinkhaApi, book: &TestBook) -> Option<(String, String)> {
    seen(api.book_crossings(book.id.clone()).expect("ends").next)
}

fn before_the_start(api: &PinkhaApi, book: &TestBook) -> Option<(String, String)> {
    seen(api.book_crossings(book.id.clone()).expect("ends").previous)
}

fn at(book: &str, leaf: &str) -> Option<(String, String)> {
    Some((book.to_string(), leaf.to_string()))
}

#[test]
fn the_ends_of_a_book_open_onto_its_neighbours_and_back() {
    on_both_backends(|api| {
        let (one, _, one_last) = filled(api, "One");
        let (two, two_first, _) = filled(api, "Two");
        let (three, _, _) = filled(api, "Three");
        link(api, &one, &two);
        link(api, &two, &three);

        // From anywhere, in one call.
        let context = api
            .leaf_book_context(one_last.clone())
            .expect("call")
            .expect("bound");
        let next = context.crossings.next.expect("a next book");
        assert_eq!(next.book_id, two.id);
        assert_eq!(next.stop.leaf_id, two_first);
        assert_eq!(next.book_title, "Two");
        assert!(context.crossings.previous.is_none());

        // Where the reader lands, the way back leads to where they were.
        let landed = api
            .leaf_context_in_book(two_first, two.id.clone())
            .expect("call")
            .expect("bound");
        assert_eq!(landed.index, 0);
        let back = landed.crossings.previous.expect("the way back");
        assert_eq!((back.book_id, back.stop.leaf_id), (one.id, one_last));
        assert_eq!(seen(landed.crossings.next), at("Three", "Three first"));
    });
}

#[test]
fn first_and_last_are_the_ones_the_neighbour_shows_now() {
    on_both_backends(|api| {
        let (one, _, _) = filled(api, "One");
        let (two, _, _) = filled(api, "Two");
        link(api, &one, &two);
        assert_eq!(past_the_end(api, &one), at("Two", "Two first"));

        sort_by_rank(api, &two, false);
        assert_eq!(past_the_end(api, &one), at("Two", "Two last"));

        // Left on another view: that one's order and filter.
        let table = json!({
            "id": Uuid::new_v4().to_string(), "name": "Table", "type_": "Table",
            "filters": [{ "property_id": two.name, "condition": { "Contains": "first" } }],
            "sorts": []
        });
        let table = api
            .add_view(two.id.clone(), table.to_string())
            .expect("table");
        api.set_active_view(two.id.clone(), table).expect("active");
        assert_eq!(past_the_end(api, &one), at("Two", "Two first"));
    });
}

#[test]
fn empty_composted_and_unreadable_neighbours_are_stepped_over() {
    on_both_backends(|api| {
        let (one, _, _) = filled(api, "One");
        let empty = book(api, "Empty");
        let (gone, _, _) = filled(api, "Gone");
        let (last, _, _) = filled(api, "Last");
        link(api, &one, &empty);
        link(api, &empty, &gone);
        link(api, &gone, &last);
        api.delete_book_cascade(gone.id.clone()).expect("discard");
        assert_eq!(past_the_end(api, &one), at("Last", "Last first"));
        assert_eq!(before_the_start(api, &last), at("One", "One last"));

        // Nothing left on that side: the chain ends.
        api.delete_book_cascade(last.id.clone()).expect("discard");
        assert_eq!(past_the_end(api, &one), None);

        // Emptying the compost closes the gap instead of cutting the chain.
        api.restore_book_cascade(last.id.clone()).expect("restore");
        api.purge_book(gone.id.clone()).expect("purge");
        assert_eq!(past_the_end(api, &one), at("Last", "Last first"));
    });
}

#[test]
fn a_composted_leaf_at_an_end_does_not_stand_in_the_way() {
    on_both_backends(|api| {
        let (one, one_first, one_last) = filled(api, "One");
        let (two, two_first, two_last) = filled(api, "Two");
        link(api, &one, &two);
        api.delete_leaf(one_last).expect("discard");
        api.delete_leaf(two_first).expect("discard");
        let context = api
            .leaf_book_context(one_first.clone())
            .expect("call")
            .expect("bound");
        assert_eq!(context.stops.len(), 1);
        assert_eq!(context.index, 0);
        assert_eq!(seen(context.crossings.next), at("Two", "Two last"));
        let landed = api
            .leaf_context_in_book(two_last, two.id)
            .expect("call")
            .expect("bound");
        assert_eq!(landed.index, 0, "the next turn back crosses");
    });
}

#[test]
fn a_leaf_in_both_books_reads_on_in_the_one_it_was_reached_in() {
    on_both_backends(|api| {
        let one = book(api, "One");
        let two = book(api, "Two");
        let shared = leaf(api, &one, "Shared", 1.0);
        // On a vault a leaf lives in one folder: binding it elsewhere moves
        // it, so the two-book case exists on SQLite only.
        api.attach_leaf_to_book(two.id.clone(), shared.clone(), "{}".into())
            .expect("attach");
        leaf(api, &two, "Two only", 2.0);
        link(api, &one, &two);
        let context = api
            .leaf_context_in_book(shared, two.id.clone())
            .expect("call")
            .expect("bound to Two");
        assert_eq!(context.book_id, two.id);
        assert_eq!(context.stops.len(), 2);
    });
}

#[test]
fn both_books_tell_the_same_link() {
    on_both_backends(|api| {
        let (one, two) = (book(api, "One"), book(api, "Two"));
        link(api, &one, &two);
        let around = |id: &str| {
            let n = api.book_neighbours(id.into()).expect("neighbours");
            (
                n.previous.map(|b| b.title_plain),
                n.next.map(|b| b.title_plain),
            )
        };
        assert_eq!(around(&one.id), (None, Some("Two".into())));
        assert_eq!(around(&two.id), (Some("One".into()), None));

        api.unlink_previous_book(two.id.clone()).expect("unlink");
        assert_eq!(around(&one.id), (None, None));
        link(api, &one, &two);
        api.unlink_next_book(one.id.clone()).expect("unlink");
        assert_eq!(around(&two.id), (None, None));
    });
}

#[test]
fn a_replacement_is_announced_and_a_loop_refused() {
    on_both_backends(|api| {
        let books = ["One", "Two", "Three"].map(|t| book(api, t));
        let [one, two, three] = &books;
        link(api, one, two);
        let effect = |first: &TestBook, second: &TestBook| {
            api.book_link_effect(first.id.clone(), second.id.clone())
                .expect("effect")
        };
        let replacing = effect(one, three);
        assert!(!replacing.loops);
        let pairs: Vec<_> = replacing
            .replaced
            .iter()
            .map(|p| (p.first.title_plain.as_str(), p.second.title_plain.as_str()))
            .collect();
        assert_eq!(pairs, [("One", "Two")]);

        assert!(effect(two, one).loops);
        assert!(matches!(
            api.link_books(two.id.clone(), one.id.clone()),
            Err(PinkhaError::InvalidOperation { detail }) if detail.contains("loop")
        ));
        assert!(
            api.link_books("pas un uuid".into(), one.id.clone())
                .is_err()
        );
    });
}

#[test]
fn in_a_vault_the_link_is_one_key_that_survives_a_rename() {
    let vault = Vault::new();
    let (one, two) = {
        let api = vault.open();
        let (one, _, _) = filled(&api, "One");
        let (two, _, _) = filled(&api, "Two");
        let untouched = vault.base("Two");
        link(&api, &one, &two);
        assert!(
            vault
                .base("One")
                .contains(&format!("next_book: {}", two.id)),
            "{}",
            vault.base("One")
        );
        // The other side is derived, so its file has nothing to say.
        assert_eq!(vault.base("Two"), untouched);
        assert!(!untouched.contains("previous"));

        // The same link again: not a byte moves (§ 17).
        let written = vault.base("One");
        link(&api, &one, &two);
        assert_eq!(vault.base("One"), written);

        api.update_book_title(two.id.clone(), "Second volume".into())
            .expect("rename");
        assert_eq!(vault.base("One"), written);
        (one, two)
    };
    let api = vault.open();
    assert_eq!(
        past_the_end(&api, &one),
        at("Second volume", "Two first"),
        "read back from the files alone"
    );
    api.unlink_previous_book(two.id).expect("unlink");
    assert!(!vault.base("One").contains("next_book"));
}

#[test]
fn a_vault_book_without_an_id_is_given_one_when_linked_to() {
    let vault = Vault::new();
    vault
        .host
        .inner()
        .write_externally(
            "Hand made/Hand made.base",
            "pinkha:\n  icon: 📚\nviews:\n  - type: table\n    name: All\n",
        )
        .expect("a file made outside Pinkha");
    let api = vault.open();
    let one = book(&api, "One");
    let hand_made = api
        .list_books()
        .expect("list")
        .into_iter()
        .find(|b| b.title_plain == "Hand made")
        .expect("listed");
    // Its id is only derived from its folder's name until now.
    assert!(!vault.base("Hand made").contains(&hand_made.id));
    api.link_books(one.id.clone(), hand_made.id.clone())
        .expect("link");
    assert!(vault.base("Hand made").contains(&hand_made.id));
    // And a later save of that book keeps it.
    api.update_book_icon(hand_made.id.clone(), Some("📗".into()))
        .expect("icon");
    assert!(vault.base("Hand made").contains(&hand_made.id));
}
