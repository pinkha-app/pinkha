use super::*;
use crate::domain::leaf::{Block, BlockContent, InlineText};

/// `at(3)` is a time three seconds into the test.
fn at(second: u32) -> String {
    format!("2026-01-01T00:00:{second:02}.000Z")
}

fn ids(group: &RecentGroup) -> Vec<Uuid> {
    group.cards.iter().map(|card| card.id).collect()
}

fn visible(group: &RecentGroup) -> Vec<Uuid> {
    group.visible_cards().map(|card| card.id).collect()
}

fn group(recents: &Recents, id: Uuid) -> &RecentGroup {
    recents.groups().iter().find(|g| g.id == id).expect("group")
}

fn set<const N: usize>(ids: [Uuid; N]) -> HashSet<Uuid> {
    ids.into_iter().collect()
}

struct Three {
    recents: Recents,
    leaves: [Uuid; 3],
    cards: [Uuid; 3],
}

/// Three leaves opened in the main group, the last one active.
fn three() -> Three {
    let mut recents = Recents::new(&at(0));
    let leaves = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
    let cards = [
        recents.open(leaves[0], &at(0)),
        recents.open(leaves[1], &at(20)),
        recents.open(leaves[2], &at(10)),
    ];
    Three {
        recents,
        leaves,
        cards,
    }
}

/// The main group holds a, b, c; « Study » holds d (active) then e;
/// « Reading » holds f. Back in the main group.
fn three_groups() -> (Recents, [Uuid; 6], Uuid, Uuid) {
    let Three {
        mut recents,
        cards: [a, b, c],
        ..
    } = three();
    let main = recents.current_group_id();
    let study = recents.add_group("Study", &at(1)).expect("study");
    let d = recents.open(Uuid::new_v4(), &at(1));
    let e = recents.open(Uuid::new_v4(), &at(2));
    recents.activate(d, &at(1));
    let reading = recents.add_group("Reading", &at(3)).expect("reading");
    let f = recents.open(Uuid::new_v4(), &at(3));
    recents.select_group(main);
    (recents, [a, b, c, d, e, f], study, reading)
}

fn place(shift: f64) -> ReadingPlace {
    ReadingPlace { block: None, shift }
}

// ── Opening, following, coming back ─────────────────────────────────────

#[test]
fn an_opened_leaf_gets_a_card_at_the_end_which_becomes_active() {
    let Three { recents, cards, .. } = three();
    assert_eq!(ids(recents.current()), cards);
    assert_eq!(recents.current().active_card_id, Some(cards[2]));
}

#[test]
fn a_leaf_opened_again_activates_its_card_instead_of_adding_one() {
    let Three {
        mut recents,
        leaves,
        cards,
    } = three();
    assert_eq!(recents.open(leaves[0], &at(30)), cards[0]);
    assert_eq!(ids(recents.current()), cards);
    assert_eq!(recents.current().active_card_id, Some(cards[0]));
    assert_eq!(
        recents.card(cards[0]).map(|c| c.opened_at.as_str()),
        Some(at(30).as_str())
    );
}

#[test]
fn the_same_leaf_has_one_card_in_each_group_that_opened_it() {
    let Three {
        mut recents,
        leaves,
        cards,
    } = three();
    recents.add_group("Study", &at(1));
    let second = recents.open(leaves[0], &at(2));
    assert_ne!(second, cards[0]);
    recents.set_place(second, leaves[0], Some(place(0.5)));
    assert_eq!(recents.card(cards[0]).and_then(|c| c.place()), None);
    assert_eq!(
        recents.card(second).and_then(|c| c.place()),
        Some(&place(0.5))
    );
}

#[test]
fn turning_a_page_makes_the_card_follow() {
    let mut recents = Recents::new(&at(0));
    let card = recents.open(Uuid::new_v4(), &at(0));
    let next = Uuid::new_v4();
    assert_eq!(recents.follow(card, next, &at(1)), card);
    assert_eq!(recents.current().cards.len(), 1);
    assert_eq!(
        recents.current().active_card().map(|c| c.leaf_id),
        Some(next)
    );
}

#[test]
fn turning_to_a_leaf_that_has_a_card_activates_that_card() {
    let Three {
        mut recents,
        leaves,
        cards,
    } = three();
    assert_eq!(recents.follow(cards[2], leaves[0], &at(30)), cards[0]);
    assert_eq!(ids(recents.current()), cards);
    assert_eq!(recents.card(cards[2]).map(|c| c.leaf_id), Some(leaves[2]));
    assert_eq!(recents.current().active_card_id, Some(cards[0]));
}

#[test]
fn turning_a_page_of_a_closed_card_opens_it_again() {
    let mut recents = Recents::new(&at(0));
    let card = recents.open(Uuid::new_v4(), &at(0));
    recents.close(card);
    let next = Uuid::new_v4();
    let reopened = recents.follow(card, next, &at(1));
    assert_eq!(
        recents.current().active_card().map(|c| c.id),
        Some(reopened)
    );
    assert_eq!(
        recents.current().active_card().map(|c| c.leaf_id),
        Some(next)
    );
}

#[test]
fn a_page_turned_in_another_group_stays_out_of_the_current_one() {
    let (mut recents, [a, .., d, _, _], study, _) = three_groups();
    let next = Uuid::new_v4();
    recents.follow(d, next, &at(40));
    assert_eq!(recents.card(d).map(|c| c.leaf_id), Some(next));
    assert_eq!(group(&recents, study).active_card_id, Some(d));
    assert_eq!(recents.current().cards.len(), 3);
    assert_ne!(recents.current().active_card_id, Some(a));
}

#[test]
fn a_card_remembers_the_place_of_each_leaf_it_turned_to() {
    let mut recents = Recents::new(&at(0));
    let first = Uuid::new_v4();
    let next = Uuid::new_v4();
    let card = recents.open(first, &at(0));
    recents.set_place(card, first, Some(place(0.25)));
    recents.follow(card, next, &at(1));
    assert_eq!(recents.card(card).and_then(|c| c.place()), None);
    recents.follow(card, first, &at(2));
    assert_eq!(
        recents.card(card).and_then(|c| c.place()),
        Some(&place(0.25))
    );
}

#[test]
fn a_page_turn_borrows_the_place_the_leaf_has_elsewhere() {
    let Three {
        mut recents,
        leaves,
        cards,
    } = three();
    recents.set_place(cards[0], leaves[0], Some(place(0.75)));
    recents.add_group("Study", &at(1));
    let card = recents.open(Uuid::new_v4(), &at(2));
    recents.follow(card, leaves[0], &at(3));
    assert_eq!(
        recents.card(card).and_then(|c| c.place()),
        Some(&place(0.75))
    );
}

#[test]
fn a_card_does_not_remember_places_without_end() {
    let mut recents = Recents::new(&at(0));
    let card = recents.open(Uuid::new_v4(), &at(0));
    let mut last = Uuid::new_v4();
    for _ in 0..PLACES_PER_CARD + 10 {
        last = Uuid::new_v4();
        recents.follow(card, last, &at(1));
        recents.set_place(card, last, Some(place(0.1)));
    }
    let places = recents.card(card).map(RecentCard::places).expect("card");
    assert_eq!(places.len(), PLACES_PER_CARD);
    assert_eq!(places.last().map(|(leaf, _)| *leaf), Some(last));
}

#[test]
fn a_page_back_on_screen_is_the_reading_again() {
    let Three {
        mut recents,
        leaves,
        cards,
    } = three();
    assert_eq!(recents.resume(cards[0], leaves[0], &at(30)), Some(cards[0]));
    assert_eq!(recents.current().active_card_id, Some(cards[0]));
}

#[test]
fn the_card_being_read_is_the_first_of_the_last_opened() {
    let Three {
        mut recents,
        leaves,
        cards: [a, b, _],
    } = three();
    recents.set_order(RecentOrder::ByHand);
    recents.activate(b, &at(30));
    recents.set_order(RecentOrder::LastOpened);
    recents.sort(&HashMap::new());
    assert_eq!(ids(recents.current())[0], b);
    recents.resume(a, leaves[0], &at(40));
    recents.sort(&HashMap::new());
    assert_eq!(ids(recents.current())[0], a);
    assert_eq!(recents.current().active_card_id, Some(a));
}

#[test]
fn a_page_of_another_group_does_not_take_over_the_reading() {
    let (mut recents, [a, ..], study, _) = three_groups();
    let leaf = recents.card(a).expect("a").leaf_id;
    recents.select_group(study);
    let active = recents.current().active_card_id;
    assert_eq!(recents.resume(a, leaf, &at(30)), None);
    assert_eq!(recents.current().active_card_id, active);
    assert_eq!(recents.current().cards.len(), 2);
}

#[test]
fn a_group_without_a_reading_adopts_the_page_on_screen() {
    let Three {
        mut recents,
        leaves,
        cards,
    } = three();
    recents.add_group("Study", &at(1));
    let adopted = recents.resume(cards[0], leaves[0], &at(2));
    assert_eq!(recents.current().active_card().map(|c| c.id), adopted);
    assert_eq!(recents.current().cards[0].leaf_id, leaves[0]);
}

// ── Closing ─────────────────────────────────────────────────────────────

#[test]
fn closing_the_active_card_names_the_next_then_the_previous_then_nothing() {
    let Three {
        mut recents,
        cards: [a, b, c],
        ..
    } = three();
    recents.activate(b, &at(30));
    recents.close(b);
    assert_eq!(recents.current().active_card_id, Some(c));
    recents.close(c);
    assert_eq!(recents.current().active_card_id, Some(a));
    recents.close(a);
    assert_eq!(recents.current().active_card_id, None);
    assert!(recents.current().cards.is_empty());
}

#[test]
fn closing_another_card_keeps_the_active_one() {
    let Three {
        mut recents,
        cards: [a, _, c],
        ..
    } = three();
    recents.close(a);
    assert_eq!(recents.current().active_card_id, Some(c));
}

#[test]
fn closing_a_selection_hands_the_reading_to_the_first_that_stays() {
    let Three {
        mut recents,
        cards: [a, b, c],
        ..
    } = three();
    recents.close_selection(&set([b, c]));
    assert_eq!(ids(recents.current()), [a]);
    assert_eq!(recents.current().active_card_id, Some(a));
}

#[test]
fn closing_a_selection_looks_in_every_group() {
    let (mut recents, [a, b, c, d, e, _], study, _) = three_groups();
    recents.close_selection(&set([b, d]));
    assert_eq!(ids(recents.current()), [a, c]);
    assert_eq!(ids(group(&recents, study)), [e]);
    assert_eq!(group(&recents, study).active_card_id, Some(e));
}

#[test]
fn closing_the_others_spares_the_pinned_cards() {
    let Three {
        mut recents,
        cards: [a, b, _],
        ..
    } = three();
    recents.set_pinned(a, true);
    recents.close_others(b);
    assert_eq!(ids(recents.current()), [a, b]);
    assert_eq!(recents.current().active_card_id, Some(b));
}

#[test]
fn closing_all_empties_the_current_group_only() {
    let (mut recents, _, study, _) = three_groups();
    recents.close_all();
    assert!(recents.current().cards.is_empty());
    assert_eq!(recents.current().active_card_id, None);
    assert_eq!(group(&recents, study).cards.len(), 2);
}

// ── Moving, duplicating, sorting ────────────────────────────────────────

#[test]
fn a_dropped_card_counts_its_place_once_taken_out() {
    let Three {
        mut recents,
        cards: [a, b, c],
        ..
    } = three();
    recents.move_to(a, 2);
    assert_eq!(ids(recents.current()), [b, c, a]);
    recents.move_to(a, 0);
    assert_eq!(ids(recents.current()), [a, b, c]);
    recents.move_to(c, 99);
    assert_eq!(ids(recents.current()), [a, b, c]);
}

#[test]
fn a_dropped_card_counts_only_the_cards_on_screen() {
    let Three {
        mut recents,
        leaves,
        cards: [a, b, c],
    } = three();
    recents.mark_reachable(|leaf| leaf != leaves[1]);
    recents.move_to(a, 1);
    assert_eq!(visible(recents.current()), [c, a]);
    recents.move_to(a, 0);
    assert_eq!(visible(recents.current()), [a, c]);
    assert!(ids(recents.current()).contains(&b));
}

#[test]
fn moving_a_selection_takes_it_from_every_group() {
    let (mut recents, [a, b, c, d, e, f], study, reading) = three_groups();
    let main = recents.current_group_id();
    recents.move_to_group(&set([f, a, d]), main);
    assert_eq!(ids(recents.current()), [a, b, c, d, f]);
    assert_eq!(recents.current_group_id(), main);
    assert_eq!(ids(group(&recents, study)), [e]);
    assert_eq!(group(&recents, study).active_card_id, Some(e));
    assert!(group(&recents, reading).cards.is_empty());
    assert_eq!(group(&recents, reading).active_card_id, None);
}

#[test]
fn a_group_that_had_no_reading_takes_the_first_card_that_arrives() {
    let Three {
        mut recents,
        cards: [a, b, c],
        ..
    } = three();
    let study = recents.add_group_aside("Study", &at(1)).expect("study");
    recents.move_to_group(&set([c, a]), study);
    assert_eq!(ids(recents.current()), [b]);
    assert_eq!(recents.current().active_card_id, Some(b));
    assert_eq!(ids(group(&recents, study)), [a, c]);
    assert_eq!(group(&recents, study).active_card_id, Some(a));
}

#[test]
fn a_leaf_moved_where_it_already_is_keeps_one_card_and_the_last_place() {
    let Three {
        mut recents,
        leaves,
        cards: [a, b, c],
    } = three();
    let study = recents.add_group("Study", &at(1)).expect("study");
    let there = recents.open(leaves[1], &at(5));
    recents.set_place(b, leaves[1], Some(place(0.9)));
    recents.move_to_group(&set([b]), study);
    assert_eq!(ids(group(&recents, study)), [there]);
    assert_eq!(
        recents.card(there).and_then(|c| c.place()),
        Some(&place(0.9))
    );
    assert_eq!(ids(&recents.groups()[0]), [a, c]);
}

#[test]
fn duplicating_puts_a_second_card_in_another_group_at_the_same_place() {
    let Three {
        mut recents,
        leaves,
        cards: [a, b, c],
    } = three();
    recents.set_place(a, leaves[0], Some(place(0.4)));
    recents.set_pinned(a, true);
    let study = recents.add_group_aside("Study", &at(1)).expect("study");
    recents.duplicate_to_group(&set([a]), study, &at(2));
    recents.duplicate_to_group(&set([a]), study, &at(3));
    assert_eq!(ids(recents.current()), [a, b, c]);
    let copies = &group(&recents, study).cards;
    assert_eq!(copies.len(), 1);
    assert_ne!(copies[0].id, a);
    assert_eq!(copies[0].leaf_id, leaves[0]);
    assert_eq!(copies[0].place(), Some(&place(0.4)));
    assert!(!copies[0].is_pinned);
}

#[test]
fn pinning_reaches_a_card_of_another_group() {
    let (mut recents, cards, study, _) = three_groups();
    recents.set_pinned(cards[3], true);
    assert!(group(&recents, study).cards[0].is_pinned);
}

#[test]
fn sorting_by_book_puts_leaves_of_no_book_last_in_their_order() {
    let Three {
        mut recents,
        leaves,
        cards: [a, b, c],
    } = three();
    let rank = HashMap::from([(leaves[2], 0)]);
    recents.set_order(RecentOrder::Book);
    recents.sort(&rank);
    assert_eq!(ids(recents.current()), [c, a, b]);
}

#[test]
fn sorting_by_last_opened_puts_the_latest_first() {
    let Three {
        mut recents,
        cards: [a, b, c],
        ..
    } = three();
    recents.sort(&HashMap::new());
    assert_eq!(ids(recents.current()), [b, c, a]);
}

#[test]
fn a_leaf_opened_again_comes_first_and_pinned_cards_stay_before_it() {
    let Three {
        mut recents,
        leaves,
        cards: [a, b, c],
    } = three();
    recents.set_pinned(c, true);
    recents.open(leaves[0], &at(50));
    recents.sort(&HashMap::new());
    assert_eq!(ids(recents.current()), [c, a, b]);
}

#[test]
fn a_card_moved_by_hand_keeps_its_place_until_an_order_is_chosen() {
    let Three {
        mut recents,
        leaves,
        cards: [a, b, c],
    } = three();
    recents.move_to(a, 0);
    assert_eq!(recents.current().order, RecentOrder::LastOpened);
    recents.move_to(a, 2);
    assert_eq!(recents.current().order, RecentOrder::ByHand);
    recents.open(leaves[1], &at(50));
    recents.sort(&HashMap::new());
    assert_eq!(ids(recents.current()), [b, c, a]);
    recents.set_order(RecentOrder::LastOpened);
    recents.sort(&HashMap::new());
    assert_eq!(recents.current().cards[0].id, b);
}

// ── Groups ──────────────────────────────────────────────────────────────

#[test]
fn a_new_group_becomes_current_and_receives_what_is_opened() {
    let Three { mut recents, .. } = three();
    let study = recents.add_group("  Study  ", &at(1));
    assert_eq!(Some(recents.current().id), study);
    assert_eq!(recents.current().name, "Study");
    recents.open(Uuid::new_v4(), &at(2));
    assert_eq!(recents.current().cards.len(), 1);
    assert_eq!(recents.groups()[0].cards.len(), 3);
}

#[test]
fn an_empty_name_is_the_main_group_s() {
    let mut recents = Recents::new(&at(0));
    assert_eq!(recents.add_group("   ", &at(1)), None);
    assert_eq!(recents.groups().len(), 1);
    let study = recents.add_group("Study", &at(1)).expect("study");
    recents.rename_group(study, "  ");
    assert_eq!(group(&recents, study).name, "Study");
    recents.rename_group(study, " Work ");
    assert_eq!(group(&recents, study).name, "Work");
    let main = recents.groups()[0].id;
    recents.rename_group(main, "Mine");
    assert!(recents.groups()[0].is_main());
}

#[test]
fn the_main_group_stays_and_deleting_the_current_one_leads_back_to_it() {
    let mut recents = Recents::new(&at(0));
    let main = recents.current_group_id();
    recents.delete_group(main);
    assert_eq!(recents.groups().len(), 1);
    let study = recents.add_group("Study", &at(1)).expect("study");
    recents.delete_group(study);
    assert_eq!(recents.current_group_id(), main);
    assert_eq!(recents.groups().len(), 1);
}

#[test]
fn reordering_groups_keeps_the_main_one_first() {
    let mut recents = Recents::new(&at(0));
    let main = recents.current_group_id();
    let a = recents.add_group("A", &at(1)).expect("a");
    let b = recents.add_group("B", &at(2)).expect("b");
    let order = |recents: &Recents| recents.groups().iter().map(|g| g.id).collect::<Vec<_>>();
    recents.move_groups(&[2], 1);
    assert_eq!(order(&recents), [main, b, a]);
    recents.move_groups(&[2], 0);
    assert_eq!(order(&recents), [main, a, b]);
    recents.move_groups(&[7], 9);
    assert_eq!(order(&recents), [main, a, b]);
}

// ── Reading back what was kept ──────────────────────────────────────────

#[test]
fn what_was_kept_is_repaired_rather_than_refused() {
    let lost = Some(Uuid::new_v4());
    let empty = Recents::restored(vec![], lost, &at(0));
    assert!(empty.current().is_main());

    let Three { recents, .. } = three();
    let mut groups = recents.groups().to_vec();
    let first = groups[0].cards[0].id;
    groups[0].active_card_id = lost;
    let twin = groups[0].cards[0].clone();
    groups[0].cards.push(RecentCard {
        id: Uuid::new_v4(),
        ..twin
    });
    let mut study = RecentGroup::new("Study", &at(0));
    study.cards.push(RecentCard::new(Uuid::new_v4(), &at(0)));
    let only = study.cards[0].id;
    groups.insert(0, study);

    let repaired = Recents::restored(groups, lost, &at(0));
    assert!(repaired.groups()[0].is_main());
    assert!(repaired.current().is_main());
    assert_eq!(repaired.current().cards.len(), 3);
    assert_eq!(repaired.current().active_card_id, Some(first));
    assert_eq!(repaired.groups()[1].active_card_id, Some(only));
}

// ── A leaf in the compost ───────────────────────────────────────────────

#[test]
fn a_composted_leaf_leaves_the_cards_and_comes_back_on_restore() {
    let Three {
        mut recents,
        leaves,
        cards: [a, b, c],
    } = three();
    recents.activate(b, &at(30));
    recents.mark_reachable(|leaf| leaf != leaves[1]);
    assert_eq!(visible(recents.current()), [a, c]);
    assert_eq!(recents.current().active_card().map(|k| k.id), Some(c));
    recents.mark_reachable(|_| true);
    assert_eq!(visible(recents.current()), [a, b, c]);
    assert_eq!(recents.current().active_card().map(|k| k.id), Some(b));
}

#[test]
fn a_leaf_deleted_for_good_takes_its_cards_with_it() {
    let Three {
        mut recents,
        leaves,
        cards: [a, _, c],
    } = three();
    assert!(recents.forget_leaves(|leaf| leaf == leaves[1]));
    assert_eq!(ids(recents.current()), [a, c]);
    assert!(!recents.forget_leaves(|leaf| leaf == leaves[1]));
}

// ── The place in the leaf ───────────────────────────────────────────────

fn paragraph(text: &str) -> Block {
    Block::new(BlockContent::Text(vec![InlineText {
        content: text.into(),
        styles: vec![],
    }]))
}

const LONG: &str = "The morning came slowly. A second sentence follows, and a third one after.";

/// The reader is at « A second sentence », in the block of rank `index`.
fn at_second_sentence(blocks: &[Block], index: usize) -> ReadingPlace {
    ReadingPlace {
        block: Some(BlockPlace {
            id: blocks[index].id,
            index: index as u32,
            character: Some(25),
            quote: "A second sentence follows".into(),
            nearby: vec![blocks[index + 1].id, blocks[index - 1].id],
        }),
        shift: 0.5,
    }
}

#[test]
fn a_place_follows_its_block_wherever_it_moves() {
    let mut blocks = vec![paragraph("One"), paragraph(LONG), paragraph("Three")];
    let place = at_second_sentence(&blocks, 1);
    let read = blocks[1].id;
    blocks.insert(0, paragraph("New"));
    let found = place.resolve(&blocks).expect("place");
    assert_eq!(found.block_id, Some(read));
    assert_eq!((found.character, found.shift), (Some(25), 0.5));
}

#[test]
fn a_place_follows_its_line_when_text_is_added_before_it() {
    let mut blocks = vec![paragraph("One"), paragraph(LONG), paragraph("Three")];
    let place = at_second_sentence(&blocks, 1);
    blocks[1].content = paragraph(&format!("Added. {LONG}")).content;
    assert_eq!(place.resolve(&blocks).and_then(|p| p.character), Some(32));
    blocks[1].content = paragraph("Short").content;
    assert_eq!(place.resolve(&blocks).and_then(|p| p.character), Some(5));
}

#[test]
fn a_place_finds_its_text_again_when_the_ids_changed() {
    let blocks = vec![paragraph("One"), paragraph(LONG), paragraph("Three")];
    let place = at_second_sentence(&blocks, 1);
    let reread = vec![paragraph("One"), paragraph("Two"), paragraph(LONG)];
    let found = place.resolve(&reread).expect("place");
    assert_eq!(found.block_id, Some(reread[2].id));
    assert_eq!(found.character, Some(25));
}

#[test]
fn a_deleted_block_hands_the_place_to_the_nearest_survivor() {
    let mut blocks = vec![paragraph("One"), paragraph(LONG), paragraph("Three")];
    let place = at_second_sentence(&blocks, 1);
    blocks.remove(1);
    let found = place.resolve(&blocks).expect("place");
    assert_eq!(found.block_id, Some(blocks[1].id));
    assert_eq!((found.character, found.shift), (Some(0), 0.0));

    let others = vec![paragraph("x"), Block::new(BlockContent::Divider)];
    let found = place.resolve(&others).expect("place");
    assert_eq!(found.block_id, Some(others[1].id));
    assert_eq!(found.character, None);
    assert_eq!(place.resolve(&[]), None);
}

/// A paragraph with a formula in it, a diagram: the screen shows something
/// else than the text, and the place counts no character.
#[test]
fn a_place_without_a_character_keeps_its_share_of_the_height() {
    let blocks = vec![paragraph("One"), paragraph(LONG), paragraph("Three")];
    let mut place = at_second_sentence(&blocks, 1);
    if let Some(block) = place.block.as_mut() {
        block.character = None;
        block.quote.clear();
    }
    let found = place.resolve(&blocks).expect("place");
    assert_eq!(found.block_id, Some(blocks[1].id));
    assert_eq!((found.character, found.shift), (None, 0.5));
}

#[test]
fn a_place_counts_in_the_text_of_titles_notes_and_comments() {
    let text = || {
        vec![InlineText {
            content: LONG.into(),
            styles: vec![],
        }]
    };
    for content in [
        BlockContent::Callout {
            kind: "note".into(),
            title: text(),
            fold: Default::default(),
        },
        BlockContent::Footnote {
            label: "1".into(),
            text: text(),
        },
        BlockContent::Comment { text: LONG.into() },
    ] {
        let blocks = vec![paragraph("One"), Block::new(content), paragraph("Three")];
        let place = at_second_sentence(&blocks, 1);
        let found = place.resolve(&blocks).expect("place");
        assert_eq!((found.character, found.shift), (Some(25), 0.5));
    }
}

#[test]
fn a_place_reaches_a_nested_block() {
    let mut parent = paragraph("Parent");
    parent.children.push(paragraph(LONG));
    let child = parent.children[0].id;
    let place = ReadingPlace {
        block: Some(BlockPlace {
            id: child,
            index: 1,
            character: Some(0),
            quote: String::new(),
            nearby: vec![],
        }),
        shift: 0.0,
    };
    let found = place.resolve(&[parent]).expect("place");
    assert_eq!(found.block_id, Some(child));
}

#[test]
fn a_place_above_the_first_block_needs_no_block() {
    let found = place(0.3).resolve(&[]).expect("place");
    assert_eq!((found.block_id, found.shift), (None, 0.3));
}

// ── Closing by themselves ────────────────────────────────────────────────

fn instant(second: u32) -> DateTime<Utc> {
    at(second).parse().expect("instant")
}

fn seconds(count: i64) -> TimeDelta {
    TimeDelta::seconds(count)
}

#[test]
fn cards_opened_before_an_instant_close_and_the_pinned_one_stays() {
    // Opened at 0, 20 and 10.
    let Three {
        mut recents,
        cards: [a, b, c],
        ..
    } = three();
    recents.set_pinned(a, true);
    assert!(recents.expire(RecentsExpiry::OpenedBefore(instant(20)), None, instant(30)));
    assert_eq!(ids(recents.current()), vec![a, b]);
    assert!(
        !ids(recents.current()).contains(&c),
        "opened at 10, before 20"
    );
    assert!(!recents.expire(RecentsExpiry::OpenedBefore(instant(20)), None, instant(30)));
}

#[test]
fn each_card_closes_after_its_own_delay() {
    let Three {
        mut recents,
        cards: [_, b, c],
        ..
    } = three();
    recents.expire(RecentsExpiry::EachIdle(seconds(15)), None, instant(24));
    assert_eq!(ids(recents.current()), vec![b, c]);
}

#[test]
fn together_after_the_last_opening_waits_for_the_last_one() {
    let mut recents = three().recents;
    let expiry = RecentsExpiry::AllIdle(seconds(15));
    assert!(!recents.expire(expiry, None, instant(34)), "20 + 15 = 35");
    assert!(recents.expire(expiry, None, instant(35)));
    assert!(recents.current().cards.is_empty());
}

#[test]
fn together_after_the_first_opening_takes_the_later_ones_too() {
    let mut recents = three().recents;
    let expiry = RecentsExpiry::AllAged(seconds(22));
    assert!(!recents.expire(expiry, None, instant(21)));
    assert!(recents.expire(expiry, None, instant(22)));
    assert!(recents.current().cards.is_empty());
}

#[test]
fn the_leaf_being_read_keeps_its_card() {
    let Three {
        mut recents,
        leaves: [first, ..],
        cards: [a, ..],
    } = three();
    let late = instant(59);
    assert!(
        !recents
            .clone()
            .expire(RecentsExpiry::AllIdle(seconds(1)), Some(first), late),
        "someone is reading: nothing is idle"
    );
    recents.expire(RecentsExpiry::EachIdle(seconds(1)), Some(first), late);
    assert_eq!(ids(recents.current()), vec![a]);
    assert_eq!(recents.current().active_card_id, Some(a));
}

#[test]
fn cards_close_in_every_group_and_an_unreadable_date_closes_nothing() {
    let (mut recents, _, study, _) = three_groups();
    let unreadable = RecentCard::restored(
        Uuid::new_v4(),
        Uuid::new_v4(),
        "yesterday".into(),
        false,
        vec![],
    );
    let kept = unreadable.id;
    let at = recents
        .groups
        .iter()
        .position(|g| g.id == study)
        .expect("study");
    recents.groups[at].cards.push(unreadable);
    recents.expire(
        RecentsExpiry::EachIdle(TimeDelta::zero()),
        None,
        instant(59),
    );
    let left: Vec<Uuid> = recents.cards().map(|card| card.id).collect();
    assert_eq!(left, vec![kept]);
    assert_eq!(group(&recents, study).active_card_id, Some(kept));
}

// ── Undoing a close or a deletion ───────────────────────────────────────

/// What `change` took off.
fn removal(
    recents: &mut Recents,
    change: impl FnOnce(&mut Recents),
) -> Option<super::RecentsRemoval> {
    let before = recents.clone();
    change(recents);
    super::RecentsRemoval::between(before, recents)
}

#[test]
fn closed_cards_come_back_where_they_were() {
    let (mut recents, ..) = three_groups();
    let before = recents.clone();
    let [a, _, c] = ids(recents.current())[..] else {
        panic!("three cards")
    };
    let taken = removal(&mut recents, |r| r.close_selection(&set([a, c]))).expect("removal");
    assert_eq!(taken.closed_count(), 2);
    assert!(taken.deleted_group().is_none());
    recents.reopen(&taken);
    assert_eq!(recents, before);
}

#[test]
fn a_deleted_group_comes_back_with_its_cards_and_is_current_again() {
    let (mut recents, _, study, _) = three_groups();
    recents.select_group(study);
    let before = recents.clone();
    let taken = removal(&mut recents, |r| r.delete_group(study)).expect("removal");
    assert_eq!(
        taken.deleted_group().map(|g| g.name.as_str()),
        Some("Study")
    );
    assert_eq!(taken.closed_count(), 2);
    recents.reopen(&taken);
    assert_eq!(recents, before);
}

#[test]
fn undoing_keeps_what_was_done_since() {
    let Three {
        mut recents,
        leaves,
        cards: [a, b, c],
    } = three();
    let taken = removal(&mut recents, Recents::close_all).expect("removal");
    let again = recents.open(leaves[1], &at(30));
    let new = recents.open(Uuid::new_v4(), &at(40));
    let aside = recents.add_group("Aside", &at(41)).expect("group");
    recents.reopen(&taken);
    let main = &recents.groups()[0];
    assert_eq!(
        main.active_card_id,
        Some(new),
        "the reading was chosen since"
    );
    assert_eq!(recents.current_group_id(), aside, "so was the group");
    let here = ids(main);
    assert!(here.contains(&a) && here.contains(&c) && here.contains(&again));
    assert!(!here.contains(&b), "one card for a leaf");
    assert_eq!(here.len(), 4);
}

#[test]
fn a_change_that_takes_nothing_off_cannot_be_undone() {
    let (mut recents, _, study, _) = three_groups();
    let main = recents.current_group_id();
    assert!(removal(&mut recents, |r| r.close(Uuid::new_v4())).is_none());
    assert!(removal(&mut recents, |r| r.delete_group(main)).is_none());
    assert!(removal(&mut recents, |r| r.select_group(study)).is_none());
}

// ── Undoing a move to another group ─────────────────────────────────────

/// What a move to `destination` took from the other groups.
fn relocation(
    recents: &mut Recents,
    destination: Uuid,
    change: impl FnOnce(&mut Recents),
) -> Option<super::RecentsRelocation> {
    let before = recents.clone();
    change(recents);
    super::RecentsRelocation::between(before, recents, destination)
}

#[test]
fn moved_cards_go_back_where_they_were() {
    let (mut recents, _, study, _) = three_groups();
    let before = recents.clone();
    let [a, _, c] = ids(recents.current())[..] else {
        panic!("three cards")
    };
    let moved = relocation(&mut recents, study, |r| {
        r.move_to_group(&set([a, c]), study)
    })
    .expect("relocation");
    assert_eq!(moved.moved_count(), 2);
    assert_eq!(moved.destination(), study);
    recents.send_back(&moved);
    assert_eq!(recents, before);
}

#[test]
fn sending_back_keeps_what_was_done_since() {
    let (mut recents, _, study, work) = three_groups();
    let main = recents.current_group_id();
    let [a, b, c] = ids(recents.current())[..] else {
        panic!("three cards")
    };
    let moved = relocation(&mut recents, study, |r| {
        r.move_to_group(&set([a, b, c]), study)
    })
    .expect("relocation");
    recents.move_to_group(&set([a]), work);
    recents.close_selection(&set([b]));
    let new = recents.open(Uuid::new_v4(), &at(40));
    recents.send_back(&moved);
    assert_eq!(ids(group(&recents, main)), vec![new, c]);
    assert_eq!(group(&recents, main).active_card_id, Some(new));
    assert!(ids(group(&recents, work)).contains(&a), "moved on since");
    assert!(!ids(group(&recents, study)).contains(&c));
}

#[test]
fn a_card_merged_into_the_destination_comes_back_and_so_does_the_other() {
    let (mut recents, _, study, _) = three_groups();
    let main = recents.current_group_id();
    let leaf = group(&recents, study).cards[0].leaf_id;
    recents.select_group(main);
    let twin = recents.open(leaf, &at(50));
    let before = recents.clone();
    let moved = relocation(&mut recents, study, |r| {
        r.move_to_group(&set([twin]), study)
    })
    .expect("relocation");
    assert!(
        recents.cards().all(|card| card.id != twin),
        "one card for a leaf"
    );
    recents.send_back(&moved);
    assert_eq!(recents, before);
}

#[test]
fn a_group_made_for_the_move_leaves_with_it() {
    let (mut recents, ..) = three_groups();
    let before = recents.clone();
    let a = ids(recents.current())[0];
    let mut probe = recents.clone();
    let aside = probe.add_group_aside("Aside", &at(30)).expect("group");
    probe.move_to_group(&set([a]), aside);
    let moved = super::RecentsRelocation::between(recents, &probe, aside).expect("relocation");
    recents = probe;
    recents.send_back(&moved);
    assert_eq!(recents, before);
}

#[test]
fn a_group_made_for_the_move_leaves_even_when_the_reader_went_there() {
    let (mut recents, ..) = three_groups();
    let main = recents.current_group_id();
    let a = ids(recents.current())[0];
    let mut after = recents.clone();
    let aside = after.add_group_aside("Aside", &at(30)).expect("group");
    after.move_to_group(&set([a]), aside);
    let moved = super::RecentsRelocation::between(recents, &after, aside).expect("relocation");
    recents = after;
    recents.select_group(aside);
    recents.send_back(&moved);
    assert_eq!(recents.current_group_id(), main);
    assert!(recents.groups().iter().all(|group| group.id != aside));
}

#[test]
fn a_move_seen_on_screen_has_nothing_to_undo() {
    let (mut recents, _, study, _) = three_groups();
    let main = recents.current_group_id();
    let theirs = group(&recents, study).cards[0].id;
    assert!(
        relocation(&mut recents, main, |r| r
            .move_to_group(&set([theirs]), main))
        .is_none(),
        "they arrive on screen"
    );
    let a = ids(recents.current())[0];
    assert!(
        relocation(&mut recents, main, |r| r.move_to_group(&set([a]), main)).is_none(),
        "already there"
    );
}
