//! The Recents tab through the FFI, on both libraries: SQLite, and a vault
//! of Markdown files.

use std::path::PathBuf;
use std::sync::Arc;

use pinkha::ffi::LocalVaultFiles;
use pinkha::infrastructure::vault::store::MemoryFileSystem;
use pinkha::{
    BlockPlaceFfi, PinkhaApi, PinkhaError, ReadingPlaceFfi, RecentChangeFfi, RecentGroupFfi,
    RecentOrderFfi, RecentsExpiryFfi, RecentsFfi,
};
use serde_json::{Value, json};
use uuid::Uuid;

/// A folder that goes with the test.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("pinkha-recents-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("folder");
        Self(dir)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn classic(folder: &Folder) -> PinkhaApi {
    let api = PinkhaApi::new(folder.path("pinkha.db")).expect("library");
    api.open_recents(folder.path("recents.db"))
        .expect("recents");
    api
}

fn vault(folder: &Folder) -> PinkhaApi {
    let api = PinkhaApi::open_vault(
        Arc::new(LocalVaultFiles::new(MemoryFileSystem::new())),
        ":memory:".to_string(),
        folder.path("cache"),
    )
    .expect("vault");
    api.open_recents(folder.path("recents.vault.db"))
        .expect("recents");
    api
}

fn current(recents: &RecentsFfi) -> &RecentGroupFfi {
    recents
        .groups
        .iter()
        .find(|group| group.id == recents.current_group_id)
        .expect("current group")
}

fn titles(recents: &RecentsFfi) -> Vec<&str> {
    current(recents)
        .cards
        .iter()
        .map(|card| card.leaf.title_plain.as_str())
        .collect()
}

fn active_title(recents: &RecentsFfi) -> Option<&str> {
    let group = current(recents);
    let active = group.active_card_id.as_ref()?;
    let card = group.cards.iter().find(|card| card.id == *active)?;
    Some(&card.leaf.title_plain)
}

fn leaf(api: &PinkhaApi, title: &str) -> String {
    api.create_leaf(title.into()).expect("leaf")
}

fn paragraph(api: &PinkhaApi, leaf: &str, text: &str) -> String {
    let content = json!({ "Text": [{ "content": text, "styles": [] }] }).to_string();
    api.add_block(leaf.into(), content).expect("block")
}

/// At the top of the screen: `quote`, `character` characters into `block`.
fn place(block: &str, index: u32, character: u32, quote: &str) -> ReadingPlaceFfi {
    ReadingPlaceFfi {
        block: Some(BlockPlaceFfi {
            id: block.into(),
            index,
            character: Some(character),
            quote: quote.into(),
            nearby: vec![],
        }),
        shift: 0.5,
    }
}

/// What holds on both libraries.
fn a_day_of_reading(api: &PinkhaApi) {
    let bread = leaf(api, "Bread");
    let soup = leaf(api, "Soup");
    let salad = leaf(api, "Salad");
    let first = api.open_recent(bread.clone()).expect("open");
    assert_eq!(first.place, None);
    api.open_recent(soup.clone()).expect("open");
    let again = api.open_recent(bread.clone()).expect("open again");
    assert_eq!(again.card_id, first.card_id);
    let recents = api.recents().expect("recents");
    assert_eq!(titles(&recents), ["Bread", "Soup"]);
    assert_eq!(active_title(&recents), Some("Bread"));

    let followed = api
        .follow_recent(first.card_id.clone(), salad.clone())
        .expect("follow");
    assert_eq!(followed.card_id, first.card_id);
    assert_eq!(titles(&api.recents().expect("recents")), ["Salad", "Soup"]);

    api.delete_leaf(salad.clone()).expect("compost");
    let recents = api.recents().expect("recents");
    assert_eq!(titles(&recents), ["Soup"]);
    assert_eq!(active_title(&recents), Some("Soup"));
    api.restore_leaf(salad.clone()).expect("restore");
    let recents = api.recents().expect("recents");
    assert_eq!(titles(&recents), ["Salad", "Soup"]);
    assert_eq!(active_title(&recents), Some("Salad"));

    api.delete_leaf(salad).expect("compost");
    api.empty_trash().expect("purge");
    api.delete_leaf(soup.clone()).expect("compost");
    api.purge_leaf(soup).expect("purge");
    let recents = api.recents().expect("recents");
    assert!(titles(&recents).is_empty());
    assert_eq!(current(&recents).active_card_id, None);
}

#[test]
fn a_day_of_reading_on_the_classic_library() {
    let folder = Folder::new();
    a_day_of_reading(&classic(&folder));
}

#[test]
fn a_day_of_reading_on_a_vault() {
    let folder = Folder::new();
    a_day_of_reading(&vault(&folder));
}

/// Several hundred blocks, one place far in: it comes back to the character
/// after a relaunch, and after the text around it changed.
fn a_place_far_into_a_long_leaf(api: &PinkhaApi) {
    let long = leaf(api, "Long");
    let mut blocks = Vec::new();
    for n in 0..400 {
        blocks.push(paragraph(
            api,
            &long,
            &format!("Paragraph {n}. The second sentence of paragraph {n} is here."),
        ));
    }
    let card = api.open_recent(long.clone()).expect("open").card_id;
    let quote = "The second sentence of paragraph 300";
    api.save_recent_place(
        card.clone(),
        long.clone(),
        Some(place(&blocks[300], 300, 15, quote)),
    )
    .expect("save place");
    let stamp = |api: &PinkhaApi| {
        let recents = api.recents().expect("recents");
        current(&recents).cards[0].place_stamp.clone()
    };
    assert_ne!(stamp(api), "");

    let found = api.open_recent(long.clone()).expect("open").place;
    let found = found.expect("a place");
    assert_eq!(found.block_id.as_deref(), Some(blocks[300].as_str()));
    assert_eq!((found.character, found.shift), (Some(15), 0.5));

    let page = api.recent_page(card.clone()).expect("page");
    let shown: Value = serde_json::from_str(&page.leaf_json).expect("json");
    let shown = shown["blocks"].as_array().expect("blocks");
    // The line read, and what shows above it under the bar.
    assert_eq!(shown[0]["id"].as_str(), Some(blocks[288].as_str()));
    assert_eq!(shown[12]["id"].as_str(), Some(blocks[300].as_str()));
    assert!(shown.len() < 100, "a page, not the leaf: {}", shown.len());

    // Typed before the line, in the same paragraph.
    let content = json!({ "Text": [{ "content": format!("Added. Paragraph 300. {quote} is here."), "styles": [] }] });
    api.update_block(long.clone(), blocks[300].clone(), content.to_string())
        .expect("edit");
    let found = api.open_recent(long.clone()).expect("open").place;
    assert_eq!(found.and_then(|place| place.character), Some(22));

    // The paragraph itself deleted: whatever took its rank.
    api.delete_block(long.clone(), blocks[300].clone())
        .expect("delete");
    let found = api.open_recent(long.clone()).expect("open").place;
    let found = found.and_then(|place| place.block_id);
    assert_eq!(found.as_deref(), Some(blocks[301].as_str()));

    api.save_recent_place(card, long, None)
        .expect("back to top");
    assert_eq!(stamp(api), "");
}

#[test]
fn a_place_far_into_a_long_leaf_on_the_classic_library() {
    let folder = Folder::new();
    a_place_far_into_a_long_leaf(&classic(&folder));
}

#[test]
fn a_place_far_into_a_long_leaf_on_a_vault() {
    let folder = Folder::new();
    a_place_far_into_a_long_leaf(&vault(&folder));
}

#[test]
fn the_same_leaf_in_two_groups_is_at_two_places_after_a_relaunch() {
    let folder = Folder::new();
    let (first, second, notes, block) = {
        let api = classic(&folder);
        let notes = leaf(&api, "Notes");
        let block = paragraph(&api, &notes, "One long enough paragraph of text.");
        let first = api.open_recent(notes.clone()).expect("open").card_id;
        api.save_recent_place(
            first.clone(),
            notes.clone(),
            Some(place(&block, 0, 4, "long")),
        )
        .expect("place");
        api.change_recents(RecentChangeFfi::AddGroup {
            name: "Study".into(),
        })
        .expect("group");
        let second = api.open_recent(notes.clone()).expect("open").card_id;
        api.save_recent_place(
            second.clone(),
            notes.clone(),
            Some(place(&block, 0, 9, "enough")),
        )
        .expect("place");
        (first, second, notes, block)
    };
    assert_ne!(first, second);

    let api = classic(&folder);
    let recents = api.recents().expect("recents");
    assert_eq!(current(&recents).name, "Study");
    let here = api.open_recent(notes.clone()).expect("open");
    assert_eq!(here.card_id, second);
    assert_eq!(here.place.and_then(|place| place.character), Some(9));
    let main = recents.groups[0].id.clone();
    api.change_recents(RecentChangeFfi::SelectGroup { group_id: main })
        .expect("select");
    let there = api.open_recent(notes).expect("open");
    assert_eq!(there.card_id, first);
    let there = there.place.expect("place");
    assert_eq!(there.character, Some(4));
    assert_eq!(there.block_id, Some(block));
}

#[test]
fn a_page_glimpsed_is_not_a_page_turned() {
    let folder = Folder::new();
    let api = classic(&folder);
    let (first, second) = (leaf(&api, "First"), leaf(&api, "Second"));
    let block = paragraph(&api, &second, "One long enough paragraph of text.");
    let card = api.open_recent(first.clone()).expect("open").card_id;
    api.follow_recent(card.clone(), second.clone())
        .expect("turn");
    let left = place(&block, 0, 9, "enough");
    api.save_recent_place(card.clone(), second.clone(), Some(left))
        .expect("place");
    api.follow_recent(card.clone(), first.clone())
        .expect("back");

    let ahead = api.glimpse_recent(card.clone(), second).expect("glimpse");
    assert_eq!(ahead.and_then(|place| place.character), Some(9));
    assert_eq!(titles(&api.recents().expect("recents")), ["First"]);
    let nowhere = api.glimpse_recent(card, first).expect("glimpse");
    assert_eq!(nowhere, None);
}

#[test]
fn restoring_a_backup_keeps_the_cards() {
    let folder = Folder::new();
    let api = classic(&folder);
    let old = leaf(&api, "Old");
    api.open_recent(old).expect("open");
    let snapshot = api
        .snapshot_library(folder.path("snapshots"), 3)
        .expect("snapshot");
    let new = leaf(&api, "New");
    api.open_recent(new).expect("open");

    let restored = api
        .restore_library(snapshot, folder.path("safety"))
        .expect("restore");
    assert_eq!(titles(&api.recents().expect("recents")), ["Old"]);
    // Undone the way it was done: the leaf is back, and so is its card.
    api.restore_library(restored.safety_copy_path, folder.path("safety"))
        .expect("undo");
    assert_eq!(titles(&api.recents().expect("recents")), ["New", "Old"]);
}

#[test]
fn sorting_by_book_follows_each_book_s_own_order() {
    let folder = Folder::new();
    let api = classic(&folder);
    let book = |title: &str| {
        let id = api.create_book(title.into()).expect("book");
        for (name, kind) in [("Name", "Title"), ("Rank", "Number")] {
            let property = json!({ "id": Uuid::new_v4().to_string(), "name": name, "type_": kind });
            api.add_property(id.clone(), property.to_string())
                .expect("property");
        }
        let json: Value =
            serde_json::from_str(&api.get_book_json(id.clone()).expect("book")).expect("json");
        let rank = json["properties"]
            .as_array()
            .and_then(|all| all.iter().find(|p| p["name"] == "Rank"))
            .and_then(|p| p["id"].as_str())
            .expect("rank")
            .to_string();
        let view = json["views"][0]["id"].as_str().expect("view").to_string();
        (id, rank, view)
    };
    let row = |(id, rank, _): &(String, String, String), title: &str, at: f64| {
        let values = json!({ rank: { "Number": at } }).to_string();
        api.create_leaf_in_book(id.clone(), title.into(), values)
            .expect("row")
    };
    let last = book("Last read");
    let first = book("First read");
    let (l1, l2) = (row(&last, "L1", 1.0), row(&last, "L2", 2.0));
    let (f1, f2) = (row(&first, "F1", 1.0), row(&first, "F2", 2.0));
    let loose = leaf(&api, "Loose");
    // « First read » comes before « Last read »; one book sorts backwards.
    api.link_books(first.0.clone(), last.0.clone())
        .expect("link");
    api.set_view_sort(last.0.clone(), last.2.clone(), Some(last.1.clone()), false)
        .expect("sort");
    for id in [loose, l1, f2, l2, f1] {
        api.open_recent(id).expect("open");
    }

    let sorted = api.sort_recents(RecentOrderFfi::Book).expect("sort");
    assert_eq!(titles(&sorted), ["F1", "F2", "L2", "L1", "Loose"]);
    let sorted = api.sort_recents(RecentOrderFfi::LastOpened).expect("sort");
    assert_eq!(titles(&sorted), ["F1", "L2", "F2", "L1", "Loose"]);
}

#[test]
fn every_change_answers_with_the_tab_as_it_is_after() {
    let folder = Folder::new();
    let api = classic(&folder);
    // The last opened comes first.
    for title in ["D", "C", "B", "A"] {
        let id = leaf(&api, title);
        api.open_recent(id).expect("open");
    }
    let change = |change| api.change_recents(change).expect("change");
    let card = |recents: &RecentsFfi, title: &str| {
        let all = recents.groups.iter().flat_map(|group| &group.cards);
        let found = all.into_iter().find(|card| card.leaf.title_plain == title);
        found.expect("card").id.clone()
    };
    let recents = api.recents().expect("recents");
    let main = recents.current_group_id.clone();
    let (a, b, c, d) = (
        card(&recents, "A"),
        card(&recents, "B"),
        card(&recents, "C"),
        card(&recents, "D"),
    );

    let moved = change(RecentChangeFfi::Move {
        card_id: a.clone(),
        destination: 2,
    });
    assert_eq!(titles(&moved), ["B", "C", "A", "D"]);
    let pinned = change(RecentChangeFfi::SetPinned {
        card_ids: vec![b.clone()],
        pinned: true,
    });
    assert!(current(&pinned).cards[0].is_pinned);
    assert_eq!(
        current(&pinned).cards[0].leaf.pinned_at,
        None,
        "the leaf itself is not pinned"
    );
    let activated = change(RecentChangeFfi::Activate { card_id: a.clone() });
    assert_eq!(active_title(&activated), Some("A"));

    let aside = change(RecentChangeFfi::MoveToNewGroup {
        card_ids: vec![c.clone(), d.clone()],
        name: "Study".into(),
        opens: false,
    });
    assert_eq!(titles(&aside), ["B", "A"]);
    let study = aside.groups[1].id.clone();
    let there = change(RecentChangeFfi::DuplicateToGroup {
        card_ids: vec![a.clone(), c.clone()],
        group_id: study.clone(),
    });
    assert_eq!(there.groups[1].cards.len(), 3, "C is there already");
    let renamed = change(RecentChangeFfi::RenameGroup {
        group_id: study.clone(),
        name: "Work".into(),
    });
    assert_eq!(renamed.groups[1].name, "Work");

    change(RecentChangeFfi::AddGroup {
        name: "Third".into(),
    });
    let ordered = change(RecentChangeFfi::MoveGroups {
        from: vec![2],
        destination: 1,
    });
    assert_eq!(ordered.groups[1].name, "Third");
    assert!(ordered.groups[0].is_main);
    let deleted = change(RecentChangeFfi::DeleteGroup {
        group_id: ordered.groups[1].id.clone(),
    });
    assert_eq!(deleted.current_group_id, main);

    let mut found = api.find_recents("a".into()).expect("find");
    assert_eq!(found.len(), 2, "A, in both groups");
    found.retain(|id| *id == a);
    assert_eq!(found, std::slice::from_ref(&a));

    let kept = change(RecentChangeFfi::CloseOthers { card_id: a.clone() });
    assert_eq!(titles(&kept), ["B", "A"], "B is pinned");
    let kept = change(RecentChangeFfi::Close { card_id: a });
    assert_eq!(titles(&kept), ["B"]);
    let kept = change(RecentChangeFfi::CloseSelection { card_ids: vec![c] });
    assert_eq!(kept.groups[1].cards.len(), 2);
    let kept = change(RecentChangeFfi::CloseAll);
    assert!(titles(&kept).is_empty());
}

#[test]
fn the_main_group_is_the_same_before_and_after_the_first_card() {
    let folder = Folder::new();
    let api = classic(&folder);
    let main = api.recents().expect("recents").current_group_id;
    assert_eq!(api.recents().expect("recents").current_group_id, main);

    api.open_recent(leaf(&api, "First")).expect("open");
    let away = RecentChangeFfi::AddGroup {
        name: "Aside".to_string(),
    };
    api.change_recents(away).expect("group");
    let back = RecentChangeFfi::SelectGroup {
        group_id: main.clone(),
    };
    let recents = api.change_recents(back).expect("back");
    assert_eq!(recents.current_group_id, main);
    assert_eq!(titles(&recents), ["First"]);
}

#[test]
fn what_is_refused() {
    let folder = Folder::new();
    let api = PinkhaApi::new(":memory:".into()).expect("api");
    let refused = |result: Result<RecentsFfi, PinkhaError>| {
        matches!(result, Err(PinkhaError::InvalidOperation { .. }))
    };
    assert!(refused(api.recents()), "before open_recents");
    api.open_recents(folder.path("recents.db")).expect("open");
    assert!(refused(api.change_recents(RecentChangeFfi::Close {
        card_id: "not an id".into()
    })));
    assert!(api.recent_page(Uuid::new_v4().to_string()).is_err());
    // A place in points of no number must not make the card unreadable.
    let id = leaf(&api, "A");
    let card = api.open_recent(id.clone()).expect("open").card_id;
    let nowhere = ReadingPlaceFfi {
        block: None,
        shift: f64::NAN,
    };
    api.save_recent_place(card, id.clone(), Some(nowhere))
        .expect("save");
    let found = api.open_recent(id).expect("open").place;
    assert_eq!(found.map(|place| place.shift), Some(0.0));
}

#[test]
fn three_hundred_cards_answer_in_one_short_crossing() {
    let folder = Folder::new();
    let api = classic(&folder);
    for n in 0..300 {
        let id = leaf(&api, &format!("Leaf {n}"));
        api.open_recent(id).expect("open");
    }
    let start = std::time::Instant::now();
    let recents = api.recents().expect("recents");
    let read = start.elapsed();
    let first = recents.groups[0].cards[0].id.clone();
    let start = std::time::Instant::now();
    api.change_recents(RecentChangeFfi::Move {
        card_id: first,
        destination: 299,
    })
    .expect("move");
    println!("300 cards: read {read:?}, change {:?}", start.elapsed());
    assert_eq!(recents.groups[0].cards.len(), 300);
}

#[test]
fn cards_close_by_themselves_and_the_leaf_on_screen_stays() {
    let folder = Folder::new();
    for api in [classic(&folder), vault(&folder)] {
        let read = api.create_leaf("Read".into()).expect("leaf");
        let idle = api.create_leaf("Idle".into()).expect("leaf");
        for leaf in [&idle, &read] {
            api.open_recent(leaf.clone()).expect("open");
        }
        let kept = |expiry, reading: Option<&String>| {
            let after = api
                .expire_recents(expiry, reading.cloned())
                .expect("expire");
            current(&after).cards.len()
        };
        let far = RecentsExpiryFfi::EachIdle { seconds: u64::MAX };
        assert_eq!(kept(far, None), 2, "a delay longer than time is never");
        let now = RecentsExpiryFfi::EachIdle { seconds: 0 };
        assert_eq!(kept(now, Some(&read)), 1);
        let later = RecentsExpiryFfi::OpenedBefore {
            instant: "2999-01-01T04:55:00+01:00".into(),
        };
        assert_eq!(kept(later, None), 0);
        assert_eq!(api.recents().expect("kept").groups[0].cards.len(), 0);
        let malformed = RecentsExpiryFfi::OpenedBefore {
            instant: "4:55".into(),
        };
        assert!(matches!(
            api.expire_recents(malformed, None),
            Err(PinkhaError::InvalidOperation { .. })
        ));
    }
}

#[test]
fn a_leaf_opened_again_goes_first_until_a_card_is_moved_by_hand() {
    let folder = Folder::new();
    let api = classic(&folder);
    let (a, b, c) = (leaf(&api, "A"), leaf(&api, "B"), leaf(&api, "C"));
    for id in [&a, &b, &c, &a] {
        api.open_recent(id.clone()).expect("open");
    }
    let recents = api.recents().expect("recents");
    assert_eq!(current(&recents).order, RecentOrderFfi::LastOpened);
    assert_eq!(titles(&recents), ["A", "C", "B"]);

    let last = current(&recents).cards[2].id.clone();
    let moved = api
        .change_recents(RecentChangeFfi::Move {
            card_id: last,
            destination: 0,
        })
        .expect("move");
    assert_eq!(current(&moved).order, RecentOrderFfi::ByHand);
    api.open_recent(c).expect("open");
    assert_eq!(titles(&api.recents().expect("recents")), ["B", "A", "C"]);
}

#[test]
fn what_is_closed_comes_back_once_with_its_place() {
    let folder = Folder::new();
    let api = classic(&folder);
    let leaf_id = leaf(&api, "One");
    let block = paragraph(&api, &leaf_id, "A line to come back to");
    let card = api.open_recent(leaf_id.clone()).expect("open").card_id;
    let here = place(&block, 0, 2, "line");
    api.save_recent_place(card.clone(), leaf_id, Some(here))
        .expect("place");

    let closed = api
        .change_recents(RecentChangeFfi::CloseAll)
        .expect("close");
    let removal = closed.removal.clone().expect("a removal");
    assert_eq!((removal.closed_cards, &removal.deleted_group), (1, &None));
    assert!(current(&closed).cards.is_empty());

    let back = api.undo_recents(removal.id.clone()).expect("reopen");
    assert_eq!(current(&back).cards[0].id, card);
    assert!(!current(&back).cards[0].place_stamp.is_empty());
    assert!(back.removal.is_none());
    assert!(api.undo_recents(removal.id).is_err(), "only once");
}

#[test]
fn a_deleted_group_says_its_name_and_only_the_last_removal_is_undone() {
    let folder = Folder::new();
    let api = classic(&folder);
    let change = |change| api.change_recents(change).expect("change");
    let card = api.open_recent(leaf(&api, "One")).expect("open").card_id;
    let group_id = change(RecentChangeFfi::AddGroup {
        name: "Study".into(),
    })
    .current_group_id;
    let deleted = change(RecentChangeFfi::DeleteGroup {
        group_id: group_id.clone(),
    })
    .removal
    .expect("a removal");
    assert_eq!(deleted.deleted_group.as_deref(), Some("Study"));
    let closed = change(RecentChangeFfi::Close { card_id: card });
    assert!(api.undo_recents(deleted.id).is_err());
    let back = api.undo_recents(closed.removal.expect("removal").id);
    assert_eq!(current(&back.expect("reopen")).cards.len(), 1);
}

#[test]
fn a_move_to_another_group_is_undone_and_so_is_the_group_made_for_it() {
    let folder = Folder::new();
    let api = classic(&folder);
    let change = |change| api.change_recents(change).expect("change");
    let card = api.open_recent(leaf(&api, "One")).expect("open").card_id;
    let main = api.recents().expect("recents").current_group_id;

    let sent = change(RecentChangeFfi::MoveToNewGroup {
        card_ids: vec![card.clone()],
        name: "Study".into(),
        opens: false,
    });
    let relocation = sent.relocation.clone().expect("a relocation");
    assert_eq!(relocation.moved_cards, 1);
    assert_eq!(relocation.group_id, sent.groups[1].id);
    assert!(sent.removal.is_none());

    let back = api.undo_recents(relocation.id.clone()).expect("undo");
    assert_eq!(back.groups.len(), 1, "the group made for the move is gone");
    assert_eq!(current(&back).id, main);
    assert_eq!(current(&back).cards[0].id, card);
    assert!(api.undo_recents(relocation.id).is_err(), "only once");
}

#[test]
fn a_move_into_the_group_on_screen_offers_nothing_to_undo() {
    let folder = Folder::new();
    let api = classic(&folder);
    let change = |change| api.change_recents(change).expect("change");
    let card = api.open_recent(leaf(&api, "One")).expect("open").card_id;
    let opened = change(RecentChangeFfi::MoveToNewGroup {
        card_ids: vec![card],
        name: "Study".into(),
        opens: true,
    });
    assert!(opened.relocation.is_none(), "the reader follows the card");
}
