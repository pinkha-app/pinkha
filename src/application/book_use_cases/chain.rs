//! Linking books so that turning past the last leaf of one opens the next
//! (#545). The links themselves are `domain::book::BookChain`; crossing from
//! one book to the other is `use_cases::page_turn`.

use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::application::unit_of_work::UnitOfWork;
use crate::domain::book::{BookChain, BookMeta, ChainDirection};

/// The books read just before and just after one, as the reader sees them:
/// composted books are stepped over.
#[derive(Debug, Clone, PartialEq)]
pub struct BookNeighbours {
    pub previous: Option<BookMeta>,
    pub next: Option<BookMeta>,
}

/// « `second` follows `first` », a link that exists now.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkedPair {
    pub first: BookMeta,
    pub second: BookMeta,
}

/// What making one book follow another would do, to tell the user first.
#[derive(Debug, Clone, PartialEq)]
pub enum BookLinkEffect {
    /// Refused: the books would follow each other in a loop.
    Loops,
    /// Accepted, and these links go. Empty when nothing is replaced.
    Replaces(Vec<LinkedPair>),
}

pub fn book_chain(uow: &dyn UnitOfWork) -> Result<BookChain, PinkhaError> {
    Ok(BookChain::new(uow.books().book_links()?))
}

pub fn book_neighbours(uow: &dyn UnitOfWork, book_id: Uuid) -> Result<BookNeighbours, PinkhaError> {
    let chain = book_chain(uow)?;
    let ids = [ChainDirection::Previous, ChainDirection::Next]
        .map(|direction| chain.neighbour(book_id, direction));
    if ids == [None, None] {
        return Ok(BookNeighbours {
            previous: None,
            next: None,
        });
    }
    let metas = uow.books().list_meta()?;
    let [previous, next] = ids.map(|id| metas.iter().find(|m| Some(m.id) == id).cloned());
    Ok(BookNeighbours { previous, next })
}

/// What [`link_books`] would do with the same two books. Writes nothing.
pub fn book_link_effect(
    uow: &dyn UnitOfWork,
    first: Uuid,
    second: Uuid,
) -> Result<BookLinkEffect, PinkhaError> {
    let chain = linkable_chain(uow, first, second)?;
    if chain.would_loop(first, second) {
        return Ok(BookLinkEffect::Loops);
    }
    let replaced = chain.replaced_by(first, second);
    if replaced.is_empty() {
        return Ok(BookLinkEffect::Replaces(vec![]));
    }
    let metas = uow.books().list_meta()?;
    let meta = |id: Uuid| {
        metas
            .iter()
            .find(|m| m.id == id)
            .cloned()
            .ok_or(PinkhaError::NotFound(id))
    };
    replaced
        .into_iter()
        .map(|(first, second)| {
            Ok(LinkedPair {
                first: meta(first)?,
                second: meta(second)?,
            })
        })
        .collect::<Result<_, _>>()
        .map(BookLinkEffect::Replaces)
}

/// Makes `second` the next book of `first`, and so `first` the previous book
/// of `second`. Whatever link either had on that side goes
/// ([`book_link_effect`] names them beforehand). A loop is refused.
pub fn link_books(uow: &dyn UnitOfWork, first: Uuid, second: Uuid) -> Result<(), PinkhaError> {
    let mut chain = linkable_chain(uow, first, second)?;
    if chain.would_loop(first, second) {
        return Err(PinkhaError::InvalidOperation(
            "these books would follow each other in a loop".to_string(),
        ));
    }
    chain.link(first, second);
    save_chain(uow, &chain)
}

/// Leaves `book_id` without a next book.
pub fn unlink_next_book(uow: &dyn UnitOfWork, book_id: Uuid) -> Result<(), PinkhaError> {
    let mut chain = book_chain(uow)?;
    chain.unlink_next(book_id);
    save_chain(uow, &chain)
}

/// Leaves `book_id` without a previous book.
pub fn unlink_previous_book(uow: &dyn UnitOfWork, book_id: Uuid) -> Result<(), PinkhaError> {
    let mut chain = book_chain(uow)?;
    chain.unlink_previous(book_id);
    save_chain(uow, &chain)
}

pub(super) fn save_chain(uow: &dyn UnitOfWork, chain: &BookChain) -> Result<(), PinkhaError> {
    for (book, next) in chain.changes() {
        uow.books().set_next_book(book, next)?;
    }
    Ok(())
}

/// The chain, once both books are known to be in the library: a composted
/// book cannot be picked.
fn linkable_chain(
    uow: &dyn UnitOfWork,
    first: Uuid,
    second: Uuid,
) -> Result<BookChain, PinkhaError> {
    let chain = book_chain(uow)?;
    match [first, second].into_iter().find(|b| !chain.is_live(*b)) {
        Some(missing) => Err(PinkhaError::NotFound(missing)),
        None => Ok(chain),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::book_repository::BookRepository;
    use crate::application::book_use_cases::{create_book, delete_book, purge_book, restore_book};
    use crate::application::unit_of_work::test_support::MockUnitOfWork;
    use crate::domain::leaf::InlineText;
    use crate::infrastructure::sqlite_book_store::SqliteBookStore;

    /// A real store: the compost is half of what is tested here.
    fn store() -> SqliteBookStore {
        SqliteBookStore::in_memory().expect("in-memory store")
    }

    fn add(uow: &dyn UnitOfWork, title: &str) -> Uuid {
        let title = vec![InlineText {
            content: title.into(),
            styles: vec![],
        }];
        create_book(uow, title, vec![]).expect("create").id
    }

    fn around(uow: &dyn UnitOfWork, book: Uuid) -> (Option<Uuid>, Option<Uuid>) {
        let n = book_neighbours(uow, book).expect("neighbours");
        (n.previous.map(|m| m.id), n.next.map(|m| m.id))
    }

    #[test]
    fn one_link_shows_from_both_books_and_edits_neither_date() {
        let store = store();
        let uow = MockUnitOfWork::with_books(&store);
        let (a, b) = (add(&uow, "A"), add(&uow, "B"));
        let dates = || -> Vec<String> {
            let mut metas = uow.books().list_meta().expect("list");
            metas.sort_by_key(|m| m.id);
            metas.into_iter().map(|m| m.updated_at).collect()
        };
        let before = dates();
        link_books(&uow, a, b).expect("link");
        assert_eq!(around(&uow, a), (None, Some(b)));
        assert_eq!(around(&uow, b), (Some(a), None));
        assert_eq!(dates(), before);

        unlink_previous_book(&uow, b).expect("unlink");
        assert_eq!(around(&uow, a), (None, None));
    }

    #[test]
    fn a_replaced_link_is_named_before_and_gone_after() {
        let store = store();
        let uow = MockUnitOfWork::with_books(&store);
        let (a, b, c) = (add(&uow, "A"), add(&uow, "B"), add(&uow, "C"));
        link_books(&uow, a, b).expect("link");
        let effect = book_link_effect(&uow, a, c).expect("effect");
        let BookLinkEffect::Replaces(pairs) = effect else {
            panic!("not a loop");
        };
        let ids: Vec<_> = pairs.iter().map(|p| (p.first.id, p.second.id)).collect();
        assert_eq!(ids, [(a, b)]);
        assert_eq!(around(&uow, a), (None, Some(b)), "asking writes nothing");

        link_books(&uow, a, c).expect("replace");
        assert_eq!(around(&uow, a), (None, Some(c)));
        assert_eq!(around(&uow, b), (None, None));
    }

    #[test]
    fn a_loop_is_refused_and_nothing_moves() {
        let store = store();
        let uow = MockUnitOfWork::with_books(&store);
        let (a, b, c) = (add(&uow, "A"), add(&uow, "B"), add(&uow, "C"));
        link_books(&uow, a, b).expect("link");
        link_books(&uow, b, c).expect("link");
        for (first, second) in [(c, a), (b, a), (a, a)] {
            assert_eq!(
                book_link_effect(&uow, first, second).expect("effect"),
                BookLinkEffect::Loops
            );
            assert!(matches!(
                link_books(&uow, first, second),
                Err(PinkhaError::InvalidOperation(_))
            ));
        }
        assert_eq!(around(&uow, b), (Some(a), Some(c)));
    }

    #[test]
    fn a_book_keeps_its_place_through_the_compost_and_hands_it_over_when_purged() {
        let store = store();
        let uow = MockUnitOfWork::with_books(&store);
        let (a, b, c) = (add(&uow, "A"), add(&uow, "B"), add(&uow, "C"));
        link_books(&uow, a, b).expect("link");
        link_books(&uow, b, c).expect("link");

        delete_book(&uow, b).expect("discard");
        assert_eq!(around(&uow, a), (None, Some(c)));
        assert_eq!(around(&uow, c), (Some(a), None));
        assert!(matches!(
            link_books(&uow, c, b),
            Err(PinkhaError::NotFound(id)) if id == b
        ));

        restore_book(&uow, b).expect("restore");
        assert_eq!(around(&uow, b), (Some(a), Some(c)));

        delete_book(&uow, b).expect("discard");
        purge_book(&uow, b).expect("purge");
        assert_eq!(around(&uow, a), (None, Some(c)), "the gap is closed");
        assert_eq!(store.load(a).expect("load").next_book_id, Some(c));
    }

    #[test]
    fn unlinking_a_composted_neighbour_does_not_restore_it() {
        let store = store();
        let uow = MockUnitOfWork::with_books(&store);
        let (a, b, c) = (add(&uow, "A"), add(&uow, "B"), add(&uow, "C"));
        link_books(&uow, a, b).expect("link");
        link_books(&uow, b, c).expect("link");
        delete_book(&uow, b).expect("discard");
        unlink_previous_book(&uow, c).expect("unlink");
        assert_eq!(around(&uow, c), (None, None));
        assert_eq!(store.list_deleted().expect("compost").len(), 1);
    }
}
