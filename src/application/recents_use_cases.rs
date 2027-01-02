//! What the Recents tab does with the library: cards, and the leaves they
//! show. The rules of the cards themselves are in [`crate::domain::recents`].

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::application::book_use_cases::{self, BookSortKey};
use crate::application::error::PinkhaError;
use crate::application::recents_repository::RecentsRepository;
use crate::application::text_fold::Query;
use crate::application::unit_of_work::UnitOfWork;
use crate::application::use_cases;
use crate::domain::book::ChainDirection;
use crate::domain::leaf::{BlockContent, Leaf, LeafMeta};
use crate::domain::recents::{ReadingPlace, RecentOrder, Recents, RecentsExpiry, ResolvedPlace};

/// How much of a leaf a card shows: well over a screenful.
const PAGE_BLOCKS: usize = 60;
/// The blocks above the line read: they show under the bar when the card
/// opens.
const PAGE_LEAD: usize = 12;
const PAGE_CHARACTERS: usize = 6_000;

/// The cards, with what the library says of the leaf of each. A leaf in the
/// compost is absent, and its cards are out of reach.
#[derive(Debug, Clone)]
pub struct RecentsView {
    pub recents: Recents,
    pub leaves: HashMap<Uuid, LeafMeta>,
}

/// A leaf on screen: the card that carries it, and where to open it.
#[derive(Debug, Clone, PartialEq)]
pub struct RecentReading {
    pub card_id: Uuid,
    /// `None` at the top of the leaf.
    pub place: Option<ResolvedPlace>,
}

/// What a card shows of its leaf when no picture of it was kept.
#[derive(Debug, Clone, PartialEq)]
pub struct RecentPage {
    /// The leaf with only the blocks around the place, from the one at the
    /// top of the visible area.
    pub leaf: Leaf,
    pub place: Option<ResolvedPlace>,
}

pub fn recents(
    uow: &dyn UnitOfWork,
    store: &dyn RecentsRepository,
) -> Result<RecentsView, PinkhaError> {
    let recents = store.load()?;
    Ok(seen_from(uow, recents))
}

/// Applies `change` to the cards as the reader sees them, and keeps the
/// result.
pub fn change_recents<T>(
    uow: &dyn UnitOfWork,
    store: &dyn RecentsRepository,
    change: impl FnOnce(&mut Recents) -> T,
) -> Result<(T, RecentsView), PinkhaError> {
    let mut view = recents(uow, store)?;
    let answer = change(&mut view.recents);
    store.save(&view.recents)?;
    Ok((answer, seen_from(uow, view.recents)))
}

/// A leaf the library cannot read now — in the compost, or its file not
/// there yet — hides its cards; it does not fail the others.
fn seen_from(uow: &dyn UnitOfWork, mut recents: Recents) -> RecentsView {
    let leaves: HashMap<Uuid, LeafMeta> = recents
        .leaf_ids()
        .into_iter()
        .filter_map(|id| Some((id, uow.leaves().load_meta(id).ok()?)))
        .collect();
    recents.mark_reachable(|id| leaves.contains_key(&id));
    let rank = if recents.follows_books() {
        // Books that cannot be read now leave the cards as they are.
        book_rank(uow).unwrap_or_default()
    } else {
        HashMap::new()
    };
    recents.sort(&rank);
    RecentsView { recents, leaves }
}

// ── Reading ─────────────────────────────────────────────────────────────

/// See [`Recents::open`].
pub fn open_recent(
    uow: &dyn UnitOfWork,
    store: &dyn RecentsRepository,
    leaf_id: Uuid,
    now: &str,
) -> Result<RecentReading, PinkhaError> {
    let mut recents = store.load()?;
    let card_id = recents.open(leaf_id, now);
    store.save(&recents)?;
    reading(uow, &recents, card_id)
}

/// See [`Recents::follow`].
pub fn follow_recent(
    uow: &dyn UnitOfWork,
    store: &dyn RecentsRepository,
    card_id: Uuid,
    leaf_id: Uuid,
    now: &str,
) -> Result<RecentReading, PinkhaError> {
    let mut recents = store.load()?;
    let card_id = recents.follow(card_id, leaf_id, now);
    store.save(&recents)?;
    reading(uow, &recents, card_id)
}

/// See [`Recents::place_ahead`].
pub fn glimpse_recent(
    uow: &dyn UnitOfWork,
    store: &dyn RecentsRepository,
    card_id: Uuid,
    leaf_id: Uuid,
) -> Result<Option<ResolvedPlace>, PinkhaError> {
    match store.load()?.place_ahead(card_id, leaf_id) {
        Some(place) => Ok(place.resolve(&uow.leaves().load(leaf_id)?.blocks)),
        None => Ok(None),
    }
}

/// See [`Recents::resume`].
pub fn resume_recent(
    uow: &dyn UnitOfWork,
    store: &dyn RecentsRepository,
    card_id: Uuid,
    leaf_id: Uuid,
    now: &str,
) -> Result<Option<Uuid>, PinkhaError> {
    let mut view = recents(uow, store)?;
    let resumed = view.recents.resume(card_id, leaf_id, now);
    if resumed.is_some() {
        store.save(&view.recents)?;
    }
    Ok(resumed)
}

fn reading(
    uow: &dyn UnitOfWork,
    recents: &Recents,
    card_id: Uuid,
) -> Result<RecentReading, PinkhaError> {
    let card = recents
        .card(card_id)
        .ok_or(PinkhaError::NotFound(card_id))?;
    let place = match card.place() {
        Some(place) => place.resolve(&uow.leaves().load(card.leaf_id)?.blocks),
        None => None,
    };
    Ok(RecentReading { card_id, place })
}

/// Notes where the reader is; `None` at the top of the leaf.
pub fn save_recent_place(
    store: &dyn RecentsRepository,
    card_id: Uuid,
    leaf_id: Uuid,
    place: Option<&ReadingPlace>,
) -> Result<(), PinkhaError> {
    store.save_place(card_id, leaf_id, place)
}

/// The part of the leaf a card shows, from where the reader left it.
pub fn recent_page(
    uow: &dyn UnitOfWork,
    store: &dyn RecentsRepository,
    card_id: Uuid,
) -> Result<RecentPage, PinkhaError> {
    let recents = store.load()?;
    let card = recents
        .card(card_id)
        .ok_or(PinkhaError::NotFound(card_id))?;
    let mut leaf = uow.leaves().load(card.leaf_id)?;
    let place = card.place().and_then(|place| place.resolve(&leaf.blocks));
    let top = place.as_ref().and_then(|place| place.block_id);
    leaf.blocks = page_from(leaf.blocks, top);
    Ok(RecentPage { leaf, place })
}

/// The root blocks around the one that holds `top`, as far as a page goes.
fn page_from(
    blocks: Vec<crate::domain::leaf::Block>,
    top: Option<Uuid>,
) -> Vec<crate::domain::leaf::Block> {
    use crate::domain::recents::reading_order;
    let first = top
        .and_then(|top| {
            blocks.iter().position(|root| {
                reading_order(std::slice::from_ref(root))
                    .iter()
                    .any(|b| b.id == top)
            })
        })
        .unwrap_or(0);
    let lead = first.min(PAGE_LEAD);
    // A numbered list is not cut in two: its numbers would start again.
    let lead_start = (0..=first - lead)
        .rev()
        .find(|&at| {
            let content = blocks.get(at).map(|block| &block.content);
            !matches!(content, Some(BlockContent::NumberedListItem(_)))
        })
        .unwrap_or(0);
    let first = first - lead_start;
    let (mut rows, mut characters) = (0, 0);
    blocks
        .into_iter()
        .skip(lead_start)
        .enumerate()
        .take_while(|(at, root)| {
            if *at < first {
                return true;
            }
            let fits = rows < PAGE_BLOCKS && characters < PAGE_CHARACTERS;
            for block in reading_order(std::slice::from_ref(root)) {
                rows += 1;
                characters += crate::application::block_text::plain_text(&block.content)
                    .map_or(0, |text| text.chars().count());
            }
            fits
        })
        .map(|(_, root)| root)
        .collect()
}

// ── Closing by themselves ───────────────────────────────────────────────

/// See [`Recents::expire`]. Writes only when a card closed.
pub fn expire_recents(
    uow: &dyn UnitOfWork,
    store: &dyn RecentsRepository,
    expiry: RecentsExpiry,
    reading: Option<Uuid>,
    now: DateTime<Utc>,
) -> Result<RecentsView, PinkhaError> {
    let mut view = recents(uow, store)?;
    if view.recents.expire(expiry, reading, now) {
        store.save(&view.recents)?;
    }
    Ok(view)
}

// ── Sorting and finding ─────────────────────────────────────────────────

/// See [`Recents::set_order`].
pub fn arrange_recents(
    uow: &dyn UnitOfWork,
    store: &dyn RecentsRepository,
    order: RecentOrder,
) -> Result<RecentsView, PinkhaError> {
    change_recents(uow, store, |recents| recents.set_order(order)).map(|(_, view)| view)
}

/// The rank of every leaf of a book: the books in the reader's own order,
/// a linked book right after the one it follows, and each book's leaves in
/// the order it shows them now. A leaf of two books keeps its first rank.
fn book_rank(uow: &dyn UnitOfWork) -> Result<HashMap<Uuid, usize>, PinkhaError> {
    let books = book_use_cases::list_books_sorted(uow, BookSortKey::Manual, true)?;
    let chain = book_use_cases::book_chain(uow)?;
    let mut read = HashSet::new();
    let mut in_order = Vec::new();
    let starts = books
        .iter()
        .filter(|book| chain.neighbour(book.id, ChainDirection::Previous).is_none());
    for book in starts.chain(&books) {
        for id in std::iter::once(book.id).chain(chain.beyond(book.id, ChainDirection::Next)) {
            if read.insert(id) {
                in_order.push(id);
            }
        }
    }
    let mut rank = HashMap::new();
    for id in in_order {
        // A book that cannot be read now ranks nothing; the others still do.
        let Ok(book) = book_use_cases::load_book_for_reading(uow, id) else {
            continue;
        };
        for stop in use_cases::page_order(&book, false) {
            let next = rank.len();
            rank.entry(stop.leaf_id).or_insert(next);
        }
    }
    Ok(rank)
}

/// The cards whose leaf's title holds `query`, by the same rule as every
/// search of the app: case and accents ignored.
pub fn find_recents(
    uow: &dyn UnitOfWork,
    store: &dyn RecentsRepository,
    query: &str,
) -> Result<Vec<Uuid>, PinkhaError> {
    let view = recents(uow, store)?;
    let query = Query::new(query);
    let titled = |leaf: &LeafMeta| -> String {
        leaf.title
            .iter()
            .map(|span| span.content.as_str())
            .collect()
    };
    Ok(view
        .recents
        .groups()
        .iter()
        .flat_map(|group| group.visible_cards())
        .filter(|card| {
            let title = view.leaves.get(&card.leaf_id).map(titled);
            title.is_some_and(|title| query.find_in_note(&title).is_some())
        })
        .map(|card| card.id)
        .collect())
}

// ── What the library lost ───────────────────────────────────────────────

/// Drops the cards of leaves that are neither in the library nor in its
/// compost. Called after a purge, the only thing that deletes for good:
/// elsewhere a missing leaf may come back — a backup restored, a vault's
/// file downloaded again.
pub fn forget_purged_leaves(
    uow: &dyn UnitOfWork,
    store: &dyn RecentsRepository,
) -> Result<(), PinkhaError> {
    let mut recents = store.load()?;
    let composted: HashSet<Uuid> = uow
        .leaves()
        .list_deleted()?
        .into_iter()
        .map(|leaf| leaf.id)
        .collect();
    let gone: HashSet<Uuid> = recents
        .leaf_ids()
        .into_iter()
        .filter(|id| {
            let missing = uow.leaves().load_meta(*id);
            matches!(missing, Err(PinkhaError::NotFound(_))) && !composted.contains(id)
        })
        .collect();
    if recents.forget_leaves(|leaf| gone.contains(&leaf)) {
        store.save(&recents)?;
    }
    Ok(())
}
