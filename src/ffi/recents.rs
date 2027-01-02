//! The Recents tab on the [`PinkhaApi`] facade.
//!
//! The cards are kept in a file of their own (`open_recents`), next to the
//! library or outside the vault. Every change answers with the whole tab, so
//! the screen draws one state, read in one crossing.

use std::collections::HashSet;

use uuid::Uuid;

use crate::application::recents_repository::RecentsRepository;
use crate::application::recents_use_cases::{self, RecentReading, RecentsView};
use crate::domain::recents::{
    BlockPlace, ReadingPlace, RecentCard, RecentOrder, Recents, RecentsExpiry, RecentsRelocation,
    RecentsRemoval, ResolvedPlace,
};
use crate::infrastructure::sqlite_recents_store::SqliteRecentsStore;

use super::types::{LeafMetaFfi, leaf_meta_to_ffi};
use super::validation::{parse_uuid, parse_uuids, to_json, validate_string};
use super::{PinkhaApi, PinkhaError};

/// Every group of the tab, main group first.
#[derive(Debug, Clone)]
pub struct RecentsFfi {
    pub groups: Vec<RecentGroupFfi>,
    pub current_group_id: String,
    /// What this very change took off, when it can be put back.
    pub removal: Option<RecentsRemovalFfi>,
    /// The move to another group this very change made, when it can be undone.
    pub relocation: Option<RecentsRelocationFfi>,
}

/// What just left the Desk. `undo_recents` puts it back; only the last change
/// that can be undone can be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentsRemovalFfi {
    pub id: String,
    pub closed_cards: u32,
    /// The name of the group that was deleted, its cards with it.
    pub deleted_group: Option<String>,
}

/// Cards just sent to a group the reader does not see. `undo_recents` sends
/// them back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentsRelocationFfi {
    pub id: String,
    pub moved_cards: u32,
    pub group_id: String,
}

/// The last change that can be undone, kept in memory only: an undo is
/// offered for seconds.
pub(super) struct KeptUndo {
    id: Uuid,
    change: Undoable,
}

enum Undoable {
    Removal(RecentsRemoval),
    Relocation(RecentsRelocation),
}

/// What a change leaves to undo.
#[derive(Clone, Copy)]
enum Leaves {
    Nothing,
    Removal,
    MoveTo(Uuid),
    MoveToNewGroup,
}

impl Leaves {
    fn after(change: &RecentChangeFfi) -> Self {
        use RecentChangeFfi as Ask;
        match change {
            Ask::Close { .. }
            | Ask::CloseSelection { .. }
            | Ask::CloseOthers { .. }
            | Ask::CloseAll
            | Ask::DeleteGroup { .. } => Self::Removal,
            // A group id that does not parse is refused with the change.
            Ask::MoveToGroup { group_id, .. } => {
                parse_uuid(group_id).map_or(Self::Nothing, Self::MoveTo)
            }
            Ask::MoveToNewGroup { .. } => Self::MoveToNewGroup,
            _ => Self::Nothing,
        }
    }

    fn undoable(self, before: Recents, after: &Recents) -> Option<Undoable> {
        let moved_to = |before, destination| {
            RecentsRelocation::between(before, after, destination).map(Undoable::Relocation)
        };
        match self {
            Self::Nothing => None,
            Self::Removal => RecentsRemoval::between(before, after).map(Undoable::Removal),
            Self::MoveTo(destination) => moved_to(before, destination),
            Self::MoveToNewGroup => {
                let made = after
                    .groups()
                    .iter()
                    .find(|group| before.groups().iter().all(|old| old.id != group.id))?
                    .id;
                moved_to(before, made)
            }
        }
    }
}

/// A group. The main one has no name: Swift shows a translated one.
#[derive(Debug, Clone)]
pub struct RecentGroupFfi {
    pub id: String,
    pub name: String,
    pub is_main: bool,
    pub cards: Vec<RecentCardFfi>,
    pub active_card_id: Option<String>,
    pub order: RecentOrderFfi,
}

/// A leaf kept open. `is_pinned` is the card's own pin, not the leaf's.
#[derive(Debug, Clone)]
pub struct RecentCardFfi {
    pub id: String,
    pub leaf: LeafMetaFfi,
    pub is_pinned: bool,
    pub opened_at: String,
    /// Changes when the place in the leaf does: with `leaf.updated_at`, it
    /// names the picture of what the card shows.
    pub place_stamp: String,
}

/// Where the reader is in a leaf: what stands at the top of the visible
/// area. See `ReadingPlace` in the domain for what each field survives.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadingPlaceFfi {
    pub block: Option<BlockPlaceFfi>,
    pub shift: f64,
}

/// `character` and `quote` count and hold Unicode scalar values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockPlaceFfi {
    pub id: String,
    pub index: u32,
    pub character: Option<u32>,
    pub quote: String,
    pub nearby: Vec<String>,
}

/// The place, found again in the leaf as it is now.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedPlaceFfi {
    pub block_id: Option<String>,
    pub character: Option<u32>,
    pub shift: f64,
}

/// The card that carries the leaf on screen, and where to open it.
#[derive(Debug, Clone)]
pub struct RecentReadingFfi {
    pub card_id: String,
    pub place: Option<ResolvedPlaceFfi>,
}

/// What a card shows when no picture of it was kept: `leaf_json` is a `Leaf`
/// with only the blocks around the place.
#[derive(Debug, Clone)]
pub struct RecentPageFfi {
    pub leaf_json: String,
    pub place: Option<ResolvedPlaceFfi>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecentOrderFfi {
    LastOpened,
    Book,
    ByHand,
}

impl From<RecentOrder> for RecentOrderFfi {
    fn from(order: RecentOrder) -> Self {
        match order {
            RecentOrder::LastOpened => Self::LastOpened,
            RecentOrder::Book => Self::Book,
            RecentOrder::ByHand => Self::ByHand,
        }
    }
}

/// See [`RecentsExpiry`]. `instant` is RFC 3339.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecentsExpiryFfi {
    OpenedBefore { instant: String },
    AllIdle { seconds: u64 },
    AllAged { seconds: u64 },
    EachIdle { seconds: u64 },
}

/// A change to the cards or the groups. Without a group in its name, it
/// applies to the current group — except a selection, taken in every group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecentChangeFfi {
    Activate {
        card_id: String,
    },
    Close {
        card_id: String,
    },
    CloseSelection {
        card_ids: Vec<String>,
    },
    CloseOthers {
        card_id: String,
    },
    CloseAll,
    SetPinned {
        card_ids: Vec<String>,
        pinned: bool,
    },
    Move {
        card_id: String,
        destination: u32,
    },
    MoveToGroup {
        card_ids: Vec<String>,
        group_id: String,
    },
    MoveToNewGroup {
        card_ids: Vec<String>,
        name: String,
        opens: bool,
    },
    DuplicateToGroup {
        card_ids: Vec<String>,
        group_id: String,
    },
    DuplicateToNewGroup {
        card_ids: Vec<String>,
        name: String,
    },
    AddGroup {
        name: String,
    },
    SelectGroup {
        group_id: String,
    },
    RenameGroup {
        group_id: String,
        name: String,
    },
    MoveGroups {
        from: Vec<u32>,
        destination: u32,
    },
    DeleteGroup {
        group_id: String,
    },
}

impl PinkhaApi {
    /// Opens the file the tab is kept in, or makes it.
    pub fn open_recents(&self, path: String) -> Result<(), PinkhaError> {
        validate_string(&path, "path")?;
        let store = SqliteRecentsStore::new(&path).map_err(PinkhaError::from)?;
        *self.recents_slot() = Some(store);
        *self.undo_slot() = None;
        Ok(())
    }

    /// Every group and card, with what the library says of each leaf. A
    /// leaf in the compost has no card here until it is restored.
    pub fn recents(&self) -> Result<RecentsFfi, PinkhaError> {
        self.with_recents(|store| recents_use_cases::recents(&self.uow(), store))
            .map(recents_to_ffi)
    }

    /// A leaf is opened: the current group gets a card for it, or activates
    /// the one it has.
    pub fn open_recent(&self, leaf_id: String) -> Result<RecentReadingFfi, PinkhaError> {
        let leaf = parse_uuid(&leaf_id)?;
        self.with_recents(|store| recents_use_cases::open_recent(&self.uow(), store, leaf, &now()))
            .map(Into::into)
    }

    /// The page turned: the card that carried the previous leaf follows.
    pub fn follow_recent(
        &self,
        card_id: String,
        leaf_id: String,
    ) -> Result<RecentReadingFfi, PinkhaError> {
        let (card, leaf) = (parse_uuid(&card_id)?, parse_uuid(&leaf_id)?);
        self.with_recents(|store| {
            recents_use_cases::follow_recent(&self.uow(), store, card, leaf, &now())
        })
        .map(Into::into)
    }

    /// Where `follow_recent` would open the leaf. Changes nothing: a page
    /// being curled shows it before the reader has decided.
    pub fn glimpse_recent(
        &self,
        card_id: String,
        leaf_id: String,
    ) -> Result<Option<ResolvedPlaceFfi>, PinkhaError> {
        let (card, leaf) = (parse_uuid(&card_id)?, parse_uuid(&leaf_id)?);
        self.with_recents(|store| recents_use_cases::glimpse_recent(&self.uow(), store, card, leaf))
            .map(|place| place.map(Into::into))
    }

    /// A page opened earlier is on screen again. Returns the card that
    /// carries it now, or `None` when the current group reads another leaf.
    pub fn resume_recent(
        &self,
        card_id: String,
        leaf_id: String,
    ) -> Result<Option<String>, PinkhaError> {
        let (card, leaf) = (parse_uuid(&card_id)?, parse_uuid(&leaf_id)?);
        self.with_recents(|store| {
            recents_use_cases::resume_recent(&self.uow(), store, card, leaf, &now())
        })
        .map(|id| id.map(|id| id.to_string()))
    }

    /// Notes where the reader is; `None` at the top of the leaf.
    pub fn save_recent_place(
        &self,
        card_id: String,
        leaf_id: String,
        place: Option<ReadingPlaceFfi>,
    ) -> Result<(), PinkhaError> {
        let (card, leaf) = (parse_uuid(&card_id)?, parse_uuid(&leaf_id)?);
        let place = place.map(place_from_ffi).transpose()?;
        self.with_recents(|store| {
            recents_use_cases::save_recent_place(store, card, leaf, place.as_ref())
        })
    }

    /// The part of its leaf a card shows, from where the reader left it.
    pub fn recent_page(&self, card_id: String) -> Result<RecentPageFfi, PinkhaError> {
        let card = parse_uuid(&card_id)?;
        let page =
            self.with_recents(|store| recents_use_cases::recent_page(&self.uow(), store, card))?;
        Ok(RecentPageFfi {
            leaf_json: to_json(&page.leaf)?,
            place: page.place.map(Into::into),
        })
    }

    /// Makes one change, and returns the tab as it is after.
    pub fn change_recents(&self, change: RecentChangeFfi) -> Result<RecentsFfi, PinkhaError> {
        let leaves = Leaves::after(&change);
        let change = parsed(change)?;
        let (undoable, view) = self.with_recents(|store| {
            recents_use_cases::change_recents(&self.uow(), store, |recents| {
                let before = (!matches!(leaves, Leaves::Nothing)).then(|| recents.clone());
                change(recents);
                before.and_then(|before| leaves.undoable(before, recents))
            })
        })?;
        let mut after = recents_to_ffi(view);
        if let Some(undoable) = undoable {
            self.keep_undo(undoable, &mut after);
        }
        Ok(after)
    }

    /// Undoes a removal or a move, once. One that is no longer the last is
    /// refused.
    pub fn undo_recents(&self, undo_id: String) -> Result<RecentsFfi, PinkhaError> {
        let id = parse_uuid(&undo_id)?;
        let kept = self
            .undo_slot()
            .take_if(|kept| kept.id == id)
            .ok_or_else(|| PinkhaError::InvalidOperation {
                detail: "this change can no longer be undone".to_string(),
            })?;
        self.with_recents(|store| {
            recents_use_cases::change_recents(&self.uow(), store, |recents| match &kept.change {
                Undoable::Removal(removal) => recents.reopen(removal),
                Undoable::Relocation(relocation) => recents.send_back(relocation),
            })
            .map(|(_, view)| view)
        })
        .map(recents_to_ffi)
    }

    /// Keeps `change` to be undone, and says in `told` what it was.
    fn keep_undo(&self, change: Undoable, told: &mut RecentsFfi) {
        let id = Uuid::new_v4();
        let count = |cards: usize| u32::try_from(cards).unwrap_or(u32::MAX);
        match &change {
            Undoable::Removal(removal) => {
                told.removal = Some(RecentsRemovalFfi {
                    id: id.to_string(),
                    closed_cards: count(removal.closed_count()),
                    deleted_group: removal.deleted_group().map(|group| group.name.clone()),
                });
            }
            Undoable::Relocation(relocation) => {
                told.relocation = Some(RecentsRelocationFfi {
                    id: id.to_string(),
                    moved_cards: count(relocation.moved_count()),
                    group_id: relocation.destination().to_string(),
                });
            }
        }
        *self.undo_slot() = Some(KeptUndo { id, change });
    }

    fn undo_slot(&self) -> std::sync::MutexGuard<'_, Option<KeptUndo>> {
        self.recents_undo.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Closes the cards whose time has come, in every group, and returns the
    /// tab as it is after. `reading_leaf_id` is the leaf on screen, if any:
    /// its card stays.
    pub fn expire_recents(
        &self,
        expiry: RecentsExpiryFfi,
        reading_leaf_id: Option<String>,
    ) -> Result<RecentsFfi, PinkhaError> {
        let expiry = expiry_from_ffi(expiry)?;
        let reading = reading_leaf_id.as_deref().map(parse_uuid).transpose()?;
        self.with_recents(|store| {
            recents_use_cases::expire_recents(
                &self.uow(),
                store,
                expiry,
                reading,
                chrono::Utc::now(),
            )
        })
        .map(recents_to_ffi)
    }

    /// Chooses the order the current group keeps, until another is chosen
    /// or a card is moved by hand.
    pub fn sort_recents(&self, order: RecentOrderFfi) -> Result<RecentsFfi, PinkhaError> {
        let order = match order {
            RecentOrderFfi::Book => RecentOrder::Book,
            RecentOrderFfi::LastOpened => RecentOrder::LastOpened,
            RecentOrderFfi::ByHand => RecentOrder::ByHand,
        };
        self.with_recents(|store| recents_use_cases::arrange_recents(&self.uow(), store, order))
            .map(recents_to_ffi)
    }

    /// The cards of every group whose title holds `query`.
    pub fn find_recents(&self, query: String) -> Result<Vec<String>, PinkhaError> {
        validate_string(&query, "query")?;
        let found =
            self.with_recents(|store| recents_use_cases::find_recents(&self.uow(), store, &query))?;
        Ok(found.into_iter().map(|id| id.to_string()).collect())
    }

    /// After a purge: the cards of leaves deleted for good go. Never fails
    /// the purge, which is done.
    pub(super) fn forget_purged_recents(&self) {
        let slot = self.recents_slot();
        if let Some(store) = slot.as_ref()
            && let Err(error) = recents_use_cases::forget_purged_leaves(&self.uow(), store)
        {
            eprintln!("recents: cards of purged leaves not dropped: {error}");
        }
    }

    /// Runs `work` alone: each change reads the tab, changes it and writes
    /// it back.
    fn with_recents<T>(
        &self,
        work: impl FnOnce(&dyn RecentsRepository) -> Result<T, crate::application::error::PinkhaError>,
    ) -> Result<T, PinkhaError> {
        let slot = self.recents_slot();
        let store = slot.as_ref().ok_or_else(|| PinkhaError::InvalidOperation {
            detail: "open_recents was not called on this API".to_string(),
        })?;
        work(store).map_err(PinkhaError::from)
    }

    pub(super) fn recents_slot(&self) -> std::sync::MutexGuard<'_, Option<SqliteRecentsStore>> {
        self.recents.lock().unwrap_or_else(|e| e.into_inner())
    }
}

type Change = Box<dyn FnOnce(&mut Recents)>;

fn parsed(change: RecentChangeFfi) -> Result<Change, PinkhaError> {
    use RecentChangeFfi as Ask;
    let selection = |ids: Vec<String>| -> Result<HashSet<Uuid>, PinkhaError> {
        Ok(parse_uuids(ids)?.into_iter().collect())
    };
    Ok(match change {
        Ask::Activate { card_id } => {
            let card = parse_uuid(&card_id)?;
            Box::new(move |recents| recents.activate(card, &now()))
        }
        Ask::Close { card_id } => {
            let card = parse_uuid(&card_id)?;
            Box::new(move |recents| recents.close(card))
        }
        Ask::CloseSelection { card_ids } => {
            let cards = selection(card_ids)?;
            Box::new(move |recents| recents.close_selection(&cards))
        }
        Ask::CloseOthers { card_id } => {
            let card = parse_uuid(&card_id)?;
            Box::new(move |recents| recents.close_others(card))
        }
        Ask::CloseAll => Box::new(Recents::close_all),
        Ask::SetPinned { card_ids, pinned } => {
            let cards = selection(card_ids)?;
            Box::new(move |recents| {
                for card in cards {
                    recents.set_pinned(card, pinned);
                }
            })
        }
        Ask::Move {
            card_id,
            destination,
        } => {
            let card = parse_uuid(&card_id)?;
            Box::new(move |recents| recents.move_to(card, destination as usize))
        }
        Ask::MoveToGroup { card_ids, group_id } => {
            let (cards, group) = (selection(card_ids)?, parse_uuid(&group_id)?);
            Box::new(move |recents| recents.move_to_group(&cards, group))
        }
        Ask::MoveToNewGroup {
            card_ids,
            name,
            opens,
        } => {
            validate_string(&name, "name")?;
            let cards = selection(card_ids)?;
            Box::new(move |recents| {
                if let Some(group) = recents.add_group_aside(&name, &now()) {
                    recents.move_to_group(&cards, group);
                    if opens {
                        recents.select_group(group);
                    }
                }
            })
        }
        Ask::DuplicateToGroup { card_ids, group_id } => {
            let (cards, group) = (selection(card_ids)?, parse_uuid(&group_id)?);
            Box::new(move |recents| recents.duplicate_to_group(&cards, group, &now()))
        }
        Ask::DuplicateToNewGroup { card_ids, name } => {
            validate_string(&name, "name")?;
            let cards = selection(card_ids)?;
            Box::new(move |recents| {
                if let Some(group) = recents.add_group_aside(&name, &now()) {
                    recents.duplicate_to_group(&cards, group, &now());
                }
            })
        }
        Ask::AddGroup { name } => {
            validate_string(&name, "name")?;
            Box::new(move |recents| {
                recents.add_group(&name, &now());
            })
        }
        Ask::SelectGroup { group_id } => {
            let group = parse_uuid(&group_id)?;
            Box::new(move |recents| recents.select_group(group))
        }
        Ask::RenameGroup { group_id, name } => {
            validate_string(&name, "name")?;
            let group = parse_uuid(&group_id)?;
            Box::new(move |recents| recents.rename_group(group, &name))
        }
        Ask::MoveGroups { from, destination } => {
            let from: Vec<usize> = from.into_iter().map(|at| at as usize).collect();
            Box::new(move |recents| recents.move_groups(&from, destination as usize))
        }
        Ask::DeleteGroup { group_id } => {
            let group = parse_uuid(&group_id)?;
            Box::new(move |recents| recents.delete_group(group))
        }
    })
}

fn expiry_from_ffi(expiry: RecentsExpiryFfi) -> Result<RecentsExpiry, PinkhaError> {
    // Longer than time itself is « never »: the longest delay there is.
    let delay = |seconds: u64| {
        i64::try_from(seconds)
            .ok()
            .and_then(chrono::TimeDelta::try_seconds)
            .unwrap_or(chrono::TimeDelta::MAX)
    };
    Ok(match expiry {
        RecentsExpiryFfi::OpenedBefore { instant } => {
            let at = chrono::DateTime::parse_from_rfc3339(&instant).map_err(|error| {
                PinkhaError::InvalidOperation {
                    detail: format!("instant: {error}"),
                }
            })?;
            RecentsExpiry::OpenedBefore(at.with_timezone(&chrono::Utc))
        }
        RecentsExpiryFfi::AllIdle { seconds } => RecentsExpiry::AllIdle(delay(seconds)),
        RecentsExpiryFfi::AllAged { seconds } => RecentsExpiry::AllAged(delay(seconds)),
        RecentsExpiryFfi::EachIdle { seconds } => RecentsExpiry::EachIdle(delay(seconds)),
    })
}

/// Microseconds: two leaves opened one right after the other have an order.
fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
}

fn recents_to_ffi(view: RecentsView) -> RecentsFfi {
    let RecentsView { recents, leaves } = view;
    let card_to_ffi = |card: &RecentCard| {
        let leaf = leaves.get(&card.leaf_id)?.clone();
        Some(RecentCardFfi {
            id: card.id.to_string(),
            leaf: leaf_meta_to_ffi(leaf),
            is_pinned: card.is_pinned,
            opened_at: card.opened_at.clone(),
            place_stamp: card.place().map(stamp).unwrap_or_default(),
        })
    };
    RecentsFfi {
        removal: None,
        relocation: None,
        current_group_id: recents.current_group_id().to_string(),
        groups: recents
            .groups()
            .iter()
            .map(|group| RecentGroupFfi {
                id: group.id.to_string(),
                name: group.name.clone(),
                is_main: group.is_main(),
                cards: group.visible_cards().filter_map(card_to_ffi).collect(),
                active_card_id: group.active_card().map(|card| card.id.to_string()),
                order: group.order.into(),
            })
            .collect(),
    }
}

fn stamp(place: &ReadingPlace) -> String {
    let block = place.block.as_ref().map_or(String::new(), |block| {
        format!("{}@{}", block.id.simple(), block.character.unwrap_or(0))
    });
    format!("{block}+{:.3}", place.shift)
}

fn place_from_ffi(place: ReadingPlaceFfi) -> Result<ReadingPlace, PinkhaError> {
    let block = place
        .block
        .map(|block| {
            validate_string(&block.quote, "quote")?;
            Ok::<_, PinkhaError>(BlockPlace {
                id: parse_uuid(&block.id)?,
                index: block.index,
                character: block.character,
                quote: block.quote,
                nearby: parse_uuids(block.nearby)?,
            })
        })
        .transpose()?;
    Ok(ReadingPlace {
        block,
        // JSON has no spelling for it, and the file would not be read back.
        shift: if place.shift.is_finite() {
            place.shift
        } else {
            0.0
        },
    })
}

impl From<ResolvedPlace> for ResolvedPlaceFfi {
    fn from(place: ResolvedPlace) -> Self {
        Self {
            block_id: place.block_id.map(|id| id.to_string()),
            character: place.character,
            shift: place.shift,
        }
    }
}

impl From<RecentReading> for RecentReadingFfi {
    fn from(reading: RecentReading) -> Self {
        Self {
            card_id: reading.card_id.to_string(),
            place: reading.place.map(Into::into),
        }
    }
}
