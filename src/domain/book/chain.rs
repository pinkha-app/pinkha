//! Books read one after the other (#545): « next book » and « previous
//! book ».
//!
//! Only one direction is stored, `Book::next_book_id`; the previous book is
//! always derived from it. « A's next is B » and « B's previous is A » are
//! therefore one fact, and cannot contradict each other.
//!
//! A chain also holds the books in the compost: they keep their own link,
//! which is how a reader steps over them, and how a restored book is back in
//! its place.

use std::collections::{BTreeMap, HashMap};

use uuid::Uuid;

/// What a store knows of one book's place in a chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BookLink {
    pub book_id: Uuid,
    /// `Book::next_book_id`, as stored.
    pub next: Option<Uuid>,
    /// False for a book in the compost.
    pub live: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainDirection {
    Next,
    Previous,
}

/// The links between the books of a library.
///
/// Two devices, or a hand-edited vault, can store what no single edit would:
/// two books with the same next one, or a loop. [`BookChain::new`] keeps the
/// links that fit together, read in the order of the book ids so that every
/// device keeps the same ones, and [`BookChain::changes`] gives the others up
/// for clearing at the next edit.
#[derive(Debug, Clone, Default)]
pub struct BookChain {
    stored: BTreeMap<Uuid, BookLink>,
    next: HashMap<Uuid, Uuid>,
    previous: HashMap<Uuid, Uuid>,
}

impl BookChain {
    pub fn new(stored: impl IntoIterator<Item = BookLink>) -> Self {
        let mut chain = Self {
            stored: stored.into_iter().map(|l| (l.book_id, l)).collect(),
            ..Self::default()
        };
        let links: Vec<(Uuid, Uuid)> = chain
            .stored
            .values()
            .filter_map(|l| l.next.map(|next| (l.book_id, next)))
            .collect();
        for (first, second) in links {
            if !chain.previous.contains_key(&second) && !chain.would_loop(first, second) {
                chain.insert(first, second);
            }
        }
        chain
    }

    pub fn is_live(&self, book: Uuid) -> bool {
        self.stored.get(&book).is_some_and(|l| l.live)
    }

    /// The live books met from `book` on, nearest first: a composted book is
    /// stepped over by following its own link.
    pub fn beyond(&self, book: Uuid, direction: ChainDirection) -> impl Iterator<Item = Uuid> + '_ {
        let links = match direction {
            ChainDirection::Next => &self.next,
            ChainDirection::Previous => &self.previous,
        };
        // `new` and `link` never let a loop in, so this ends.
        std::iter::successors(links.get(&book).copied(), |b| links.get(b).copied())
            .filter(|b| self.is_live(*b))
    }

    /// The book a reader sees as the next (or previous) one.
    pub fn neighbour(&self, book: Uuid, direction: ChainDirection) -> Option<Uuid> {
        self.beyond(book, direction).next()
    }

    /// Whether « `second` follows `first` » would bring the reader back to
    /// where they started.
    pub fn would_loop(&self, first: Uuid, second: Uuid) -> bool {
        let mut at = Some(second);
        while let Some(book) = at {
            if book == first {
                return true;
            }
            at = self.next.get(&book).copied();
        }
        false
    }

    /// The links, as the reader sees them, that « `second` follows `first` »
    /// would undo: each book has at most one next and one previous.
    pub fn replaced_by(&self, first: Uuid, second: Uuid) -> Vec<(Uuid, Uuid)> {
        let after_first = self.neighbour(first, ChainDirection::Next);
        if after_first == Some(second) {
            return vec![];
        }
        let before_second = self.neighbour(second, ChainDirection::Previous);
        after_first
            .map(|next| (first, next))
            .into_iter()
            .chain(before_second.map(|previous| (previous, second)))
            .collect()
    }

    /// Makes `second` follow `first`. The caller has refused loops.
    pub fn link(&mut self, first: Uuid, second: Uuid) {
        if self.neighbour(first, ChainDirection::Next) == Some(second) {
            // Already so, perhaps across a composted book that keeps its place.
            return;
        }
        self.unlink_next(first);
        self.unlink_previous(second);
        self.insert(first, second);
    }

    pub fn unlink_next(&mut self, book: Uuid) {
        if let Some(next) = self.next.remove(&book) {
            self.previous.remove(&next);
        }
    }

    pub fn unlink_previous(&mut self, book: Uuid) {
        if let Some(previous) = self.previous.remove(&book) {
            self.next.remove(&previous);
        }
    }

    /// Takes a book out for good and joins its two neighbours, so that
    /// emptying the compost does not cut a chain that read through it.
    pub fn remove(&mut self, book: Uuid) {
        let previous = self.previous.get(&book).copied();
        let next = self.next.get(&book).copied();
        self.unlink_previous(book);
        self.unlink_next(book);
        self.stored.remove(&book);
        if let (Some(previous), Some(next)) = (previous, next) {
            self.insert(previous, next);
        }
    }

    /// The `next_book_id` to store, for each book whose stored one differs.
    /// Cleared links come first: writing them in this order never leaves two
    /// books claiming the same next one, even if a write fails midway.
    pub fn changes(&self) -> Vec<(Uuid, Option<Uuid>)> {
        let mut changes: Vec<(Uuid, Option<Uuid>)> = self
            .stored
            .values()
            .map(|l| (l.book_id, l.next, self.next.get(&l.book_id).copied()))
            .filter(|(_, stored, wanted)| stored != wanted)
            .map(|(book, _, wanted)| (book, wanted))
            .collect();
        changes.sort_by_key(|(_, wanted)| wanted.is_some());
        changes
    }

    fn insert(&mut self, first: Uuid, second: Uuid) {
        self.next.insert(first, second);
        self.previous.insert(second, first);
    }
}

#[cfg(test)]
mod tests {
    use super::ChainDirection::{Next, Previous};
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn live(book: u128, next: Option<u128>) -> BookLink {
        BookLink {
            book_id: id(book),
            next: next.map(id),
            live: true,
        }
    }

    fn composted(book: u128, next: Option<u128>) -> BookLink {
        BookLink {
            live: false,
            ..live(book, next)
        }
    }

    #[test]
    fn the_previous_book_is_the_next_one_read_backwards() {
        let chain = BookChain::new([live(1, Some(2)), live(2, Some(3)), live(3, None)]);
        assert_eq!(chain.neighbour(id(1), Next), Some(id(2)));
        assert_eq!(chain.neighbour(id(2), Previous), Some(id(1)));
        assert_eq!(chain.neighbour(id(1), Previous), None);
        assert_eq!(chain.neighbour(id(3), Next), None);
        assert!(chain.changes().is_empty());
    }

    #[test]
    fn a_composted_book_is_stepped_over_both_ways() {
        let chain = BookChain::new([
            live(1, Some(2)),
            composted(2, Some(3)),
            composted(3, Some(4)),
            live(4, Some(5)),
            composted(5, None),
        ]);
        assert_eq!(chain.neighbour(id(1), Next), Some(id(4)));
        assert_eq!(chain.neighbour(id(4), Previous), Some(id(1)));
        assert_eq!(chain.neighbour(id(4), Next), None, "nothing live is left");
    }

    #[test]
    fn a_link_to_a_vanished_book_ends_the_chain_and_is_kept() {
        let chain = BookChain::new([live(1, Some(9))]);
        assert_eq!(chain.neighbour(id(1), Next), None);
        assert!(chain.changes().is_empty(), "it may only not be here yet");
    }

    #[test]
    fn a_loop_is_seen_however_long_and_through_the_compost() {
        let chain = BookChain::new([live(1, Some(2)), composted(2, Some(3)), live(3, None)]);
        assert!(chain.would_loop(id(3), id(1)));
        assert!(chain.would_loop(id(1), id(1)));
        assert!(!chain.would_loop(id(1), id(3)));
    }

    #[test]
    fn linking_replaces_what_both_books_had() {
        let mut chain = BookChain::new([
            live(1, Some(2)),
            live(2, None),
            live(3, Some(4)),
            live(4, None),
        ]);
        assert_eq!(
            chain.replaced_by(id(1), id(4)),
            [(id(1), id(2)), (id(3), id(4))]
        );
        chain.link(id(1), id(4));
        assert_eq!(chain.neighbour(id(1), Next), Some(id(4)));
        assert_eq!(chain.neighbour(id(2), Previous), None);
        assert_eq!(chain.neighbour(id(3), Next), None);
        assert_eq!(
            chain.changes(),
            [(id(3), None), (id(1), Some(id(4)))],
            "the cleared link is written first"
        );
    }

    #[test]
    fn linking_again_what_is_linked_changes_nothing() {
        let mut chain = BookChain::new([live(1, Some(2)), composted(2, Some(3)), live(3, None)]);
        assert!(chain.replaced_by(id(1), id(3)).is_empty());
        chain.link(id(1), id(3));
        assert!(
            chain.changes().is_empty(),
            "the composted book stays between"
        );
    }

    #[test]
    fn a_replaced_link_across_the_compost_is_named_as_it_is_seen() {
        let mut chain = BookChain::new([
            live(1, Some(2)),
            composted(2, Some(3)),
            live(3, None),
            live(4, None),
        ]);
        assert_eq!(chain.replaced_by(id(4), id(3)), [(id(1), id(3))]);
        chain.link(id(4), id(3));
        assert_eq!(chain.neighbour(id(1), Next), None);
        assert_eq!(chain.neighbour(id(3), Previous), Some(id(4)));
    }

    #[test]
    fn unlinking_from_either_side_is_the_same_edit() {
        let links = [live(1, Some(2)), live(2, None)];
        let mut from_first = BookChain::new(links);
        from_first.unlink_next(id(1));
        let mut from_second = BookChain::new(links);
        from_second.unlink_previous(id(2));
        assert_eq!(from_first.changes(), from_second.changes());
        assert_eq!(from_first.changes(), [(id(1), None)]);
    }

    #[test]
    fn a_removed_book_joins_its_neighbours() {
        let mut chain = BookChain::new([live(1, Some(2)), composted(2, Some(3)), live(3, None)]);
        chain.remove(id(2));
        assert_eq!(chain.neighbour(id(1), Next), Some(id(3)));
        assert_eq!(chain.changes(), [(id(1), Some(id(3)))]);

        // At the end of a chain there is nothing to join.
        chain.remove(id(3));
        assert_eq!(chain.changes(), [(id(1), None)]);
    }

    #[test]
    fn conflicting_links_from_two_devices_are_settled_the_same_everywhere() {
        // 1 and 2 both claim 3; 3 → 4 → 3 loops.
        let links = [
            live(2, Some(3)),
            live(1, Some(3)),
            live(4, Some(3)),
            live(3, Some(4)),
        ];
        let mut reversed = links;
        reversed.reverse();
        for stored in [links, reversed] {
            let chain = BookChain::new(stored);
            assert_eq!(chain.neighbour(id(3), Previous), Some(id(1)));
            assert_eq!(chain.neighbour(id(2), Next), None);
            assert_eq!(chain.neighbour(id(3), Next), Some(id(4)));
            assert_eq!(chain.neighbour(id(4), Next), None);
            assert_eq!(chain.changes(), [(id(2), None), (id(4), None)]);
        }
        // A book that names itself leads nowhere.
        let alone = BookChain::new([live(1, Some(1))]);
        assert_eq!(alone.neighbour(id(1), Next), None);
    }
}
