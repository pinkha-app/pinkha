//! The order a reader gave by hand to one screen: the Library, a shelf.
//!
//! It is the screen's own list of ids, not the leaves' `manual_order`: that
//! one is the Pinned section's, and moving a row here must not move a pin.

use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use super::library_order::{BookSortKey, LibraryItem, sort_items};

/// `items` in the order of `arrangement`. An item never placed by hand comes
/// first, newest first: a new leaf would be lost at the end of a long list.
pub fn arrange(mut items: Vec<LibraryItem>, arrangement: &[Uuid]) -> Vec<Uuid> {
    let places: HashMap<Uuid, usize> = arrangement
        .iter()
        .enumerate()
        .map(|(place, id)| (*id, place))
        .collect();
    sort_items(&mut items, BookSortKey::Created, false);
    // Stable: the unplaced ones, all `None`, keep the order just given.
    items.sort_by_key(|item| places.get(&item.id).copied());
    items.into_iter().map(|item| item.id).collect()
}

/// The arrangement once the rows on screen read `shown`. What is not on
/// screen (books hidden, a leaf in the compost) keeps its place.
pub fn rearrange(arrangement: &[Uuid], shown: &[Uuid]) -> Vec<Uuid> {
    let on_screen: HashSet<Uuid> = shown.iter().copied().collect();
    let places = arrangement
        .iter()
        .filter(|id| on_screen.contains(id))
        .count();
    let (unplaced, placed) = shown.split_at(shown.len().saturating_sub(places));
    let mut placed = placed.iter().copied();
    let mut result = unplaced.to_vec();
    for id in arrangement {
        if on_screen.contains(id) {
            result.extend(placed.next());
        } else {
            result.push(*id);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn item(n: u128, created: &str) -> LibraryItem {
        LibraryItem {
            id: id(n),
            title: String::new(),
            created_at: created.to_string(),
            updated_at: created.to_string(),
            published_at: created.to_string(),
            manual_order: Some(n as i32),
        }
    }

    #[test]
    fn items_follow_the_arrangement_and_new_ones_come_first() {
        let items = vec![
            item(1, "2026-01-01T00:00:00Z"),
            item(2, "2026-01-02T00:00:00Z"),
            item(3, "2026-01-03T00:00:00Z"),
            item(4, "2026-01-04T00:00:00Z"),
        ];
        assert_eq!(
            arrange(items, &[id(2), id(1)]),
            [id(4), id(3), id(2), id(1)]
        );
    }

    #[test]
    fn an_arrangement_naming_a_gone_item_is_harmless() {
        let items = vec![item(1, "2026-01-01T00:00:00Z")];
        assert_eq!(arrange(items, &[id(9), id(1)]), [id(1)]);
    }

    #[test]
    fn what_is_not_on_screen_keeps_its_place() {
        let arrangement = [id(1), id(8), id(2), id(3)];
        assert_eq!(
            rearrange(&arrangement, &[id(3), id(1), id(2)]),
            [id(3), id(8), id(1), id(2)]
        );
    }

    #[test]
    fn what_was_never_placed_is_placed_by_the_move() {
        assert_eq!(
            rearrange(&[id(1), id(2)], &[id(5), id(2), id(1)]),
            [id(5), id(2), id(1)]
        );
        assert_eq!(rearrange(&[], &[id(2), id(1)]), [id(2), id(1)]);
    }

    /// What is shown after a move is what the finger left.
    #[test]
    fn a_move_reads_back_as_it_was_made() {
        let items: Vec<_> = (1..=5).map(|n| item(n, "2026-01-01T00:00:00Z")).collect();
        let shown = [id(4), id(2), id(5), id(1), id(3)];
        let arrangement = rearrange(&[id(3), id(7), id(1)], &shown);
        assert_eq!(arrange(items, &arrangement), shown);
    }
}
