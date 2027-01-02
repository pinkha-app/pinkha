//! The Recents tab: the leaves the reader keeps open, as cards in groups.
//!
//! A value, and nothing else: every operation is a pure mutation, tested
//! without a disk or a screen. The store keeps it, the use cases enrich it
//! with what the library knows of each leaf.
//!
//! A card's pin ([`RecentCard::is_pinned`]) is not a leaf's pin
//! (`Leaf::pinned_at`): the first keeps a card at hand in this tab, the
//! second keeps a leaf at the top of the Library.
//!
//! **Out of reach.** A card whose leaf is in the compost keeps its row — the
//! leaf may come back — but the reader does not see it. The use cases mark
//! such cards ([`Recents::mark_reachable`]) right after reading them, and
//! every operation here counts places among the cards the reader sees.

mod place;
mod relocation;
mod removal;
#[cfg(test)]
mod tests;

pub(crate) use place::reading_order;
pub use place::{BlockPlace, ReadingPlace, ResolvedPlace};
pub use relocation::RecentsRelocation;
pub use removal::RecentsRemoval;

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, TimeDelta, Utc};
use uuid::Uuid;

/// How many leaves one card remembers the place of. A card that turned the
/// pages of a long book would otherwise grow without end.
const PLACES_PER_CARD: usize = 64;

/// The order a group keeps its cards in. Pinned cards come first, but in
/// [`RecentOrder::ByHand`], where nothing moves by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum RecentOrder {
    /// Last opened first.
    #[default]
    LastOpened,
    /// By book, then the order that book shows its leaves in. Leaves of no
    /// book come last.
    Book,
    /// Where the reader put them; a new one goes last.
    ByHand,
}

/// What makes cards close by themselves. A pinned card never does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecentsExpiry {
    /// Every card last opened before an instant: a set time of the day.
    OpenedBefore(DateTime<Utc>),
    /// All of them, once none was opened for this long.
    AllIdle(TimeDelta),
    /// All of them, once the one opened first was, this long ago.
    AllAged(TimeDelta),
    /// Each on its own, this long after it was last opened.
    EachIdle(TimeDelta),
}

/// A leaf kept open, and where the reader is in it.
#[derive(Debug, Clone, PartialEq)]
pub struct RecentCard {
    pub id: Uuid,
    pub leaf_id: Uuid,
    /// RFC 3339, UTC: comparing the text compares the instants.
    pub opened_at: String,
    /// Kept ahead of the others, and spared by « Close other tabs ».
    pub is_pinned: bool,
    /// Where the reader left each leaf this card has shown, last one last.
    /// The place belongs to the card: the same leaf in two groups can be at
    /// two places.
    places: Vec<(Uuid, ReadingPlace)>,
    /// False while the leaf is in the compost. Never stored.
    reachable: bool,
}

impl RecentCard {
    pub fn new(leaf_id: Uuid, now: &str) -> Self {
        Self::restored(Uuid::new_v4(), leaf_id, now.to_string(), false, Vec::new())
    }

    /// A card as the store kept it.
    pub fn restored(
        id: Uuid,
        leaf_id: Uuid,
        opened_at: String,
        is_pinned: bool,
        places: Vec<(Uuid, ReadingPlace)>,
    ) -> Self {
        Self {
            id,
            leaf_id,
            opened_at,
            is_pinned,
            places,
            reachable: true,
        }
    }

    pub fn is_reachable(&self) -> bool {
        self.reachable
    }

    /// Where the reader left the leaf the card shows; `None` at its top.
    pub fn place(&self) -> Option<&ReadingPlace> {
        self.place_in(self.leaf_id)
    }

    pub fn place_in(&self, leaf_id: Uuid) -> Option<&ReadingPlace> {
        self.places
            .iter()
            .find(|(leaf, _)| *leaf == leaf_id)
            .map(|(_, place)| place)
    }

    pub fn places(&self) -> &[(Uuid, ReadingPlace)] {
        &self.places
    }

    fn set_place(&mut self, leaf_id: Uuid, place: Option<ReadingPlace>) {
        self.places.retain(|(leaf, _)| *leaf != leaf_id);
        if let Some(place) = place {
            self.places.push((leaf_id, place));
        }
        let excess = self.places.len().saturating_sub(PLACES_PER_CARD);
        self.places.drain(..excess);
    }
}

/// A set of cards around a subject — or the main group.
#[derive(Debug, Clone, PartialEq)]
pub struct RecentGroup {
    pub id: Uuid,
    /// Empty for the main group, whose name is translated on screen.
    pub name: String,
    pub cards: Vec<RecentCard>,
    /// The card being read in this group. Read it through
    /// [`RecentGroup::active_card`], which steps over a card out of reach.
    pub active_card_id: Option<Uuid>,
    pub created_at: String,
    pub order: RecentOrder,
}

impl RecentGroup {
    pub fn new(name: &str, now: &str) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.to_string(),
            cards: Vec::new(),
            active_card_id: None,
            created_at: now.to_string(),
            order: RecentOrder::default(),
        }
    }

    /// The main group has one identity, everywhere and from before the first
    /// save: read twice, a library without cards must answer the same.
    fn main(now: &str) -> Self {
        Self {
            id: Uuid::nil(),
            ..Self::new("", now)
        }
    }

    pub fn is_main(&self) -> bool {
        self.name.is_empty()
    }

    /// The cards the reader sees, in order.
    pub fn visible_cards(&self) -> impl DoubleEndedIterator<Item = &RecentCard> {
        self.cards.iter().filter(|card| card.reachable)
    }

    /// The card being read. When its leaf is out of reach, the one a close
    /// would have handed over to: the next, else the previous. The stored
    /// choice does not move, so a restored leaf finds its card active again.
    pub fn active_card(&self) -> Option<&RecentCard> {
        let at = self.position(self.active_card_id?)?;
        self.cards[at..]
            .iter()
            .chain(self.cards[..at].iter().rev())
            .find(|card| card.reachable)
    }

    /// The card at `at` is the one being read, so also the last opened:
    /// sorted that way, the reading is the first card.
    fn read(&mut self, at: usize, now: &str) {
        self.cards[at].opened_at = now.to_string();
        self.active_card_id = Some(self.cards[at].id);
    }

    fn position(&self, card_id: Uuid) -> Option<usize> {
        self.cards.iter().position(|card| card.id == card_id)
    }

    fn position_of_leaf(&self, leaf_id: Uuid) -> Option<usize> {
        self.cards.iter().position(|card| card.leaf_id == leaf_id)
    }

    /// Takes these cards out, and returns them in their order. When the
    /// active one leaves, the first that stays takes over.
    fn take(&mut self, card_ids: &HashSet<Uuid>) -> Vec<RecentCard> {
        let (taken, kept): (Vec<_>, Vec<_>) = self
            .cards
            .drain(..)
            .partition(|card| card_ids.contains(&card.id));
        self.cards = kept;
        if self
            .active_card_id
            .is_some_and(|active| card_ids.contains(&active))
        {
            self.active_card_id = self.first_card_id();
        }
        taken
    }

    fn first_card_id(&self) -> Option<Uuid> {
        let first = self.visible_cards().next().or(self.cards.first());
        first.map(|card| card.id)
    }

    /// Cards arriving from another group, at the end. See
    /// [`Recents::move_to_group`] for a leaf that is already here.
    fn receive(&mut self, cards: Vec<RecentCard>) {
        for card in cards {
            match self.position_of_leaf(card.leaf_id) {
                Some(at) => {
                    let here = &mut self.cards[at];
                    if card.opened_at > here.opened_at {
                        here.set_place(card.leaf_id, card.place().cloned());
                        here.opened_at = card.opened_at;
                    }
                }
                None => self.cards.push(card),
            }
        }
        if self.active_card_id.is_none() {
            self.active_card_id = self.first_card_id();
        }
    }
}

/// Every group, and the one being looked at.
#[derive(Debug, Clone, PartialEq)]
pub struct Recents {
    groups: Vec<RecentGroup>,
    current_group_id: Uuid,
}

impl Recents {
    /// One group, the main one, without a card.
    pub fn new(now: &str) -> Self {
        let main = RecentGroup::main(now);
        Self {
            current_group_id: main.id,
            groups: vec![main],
        }
    }

    /// What the store read, repaired rather than refused: there is always a
    /// main group, first; the current group exists; a group with cards has
    /// one of its own active; no leaf has two cards in a group.
    pub fn restored(
        mut groups: Vec<RecentGroup>,
        current_group_id: Option<Uuid>,
        now: &str,
    ) -> Self {
        match groups.iter().position(RecentGroup::is_main) {
            Some(0) => {}
            Some(at) => {
                let main = groups.remove(at);
                groups.insert(0, main);
            }
            None => groups.insert(0, RecentGroup::main(now)),
        }
        for group in &mut groups {
            let mut seen = HashSet::new();
            group.cards.retain(|card| seen.insert(card.leaf_id));
            let active = group.active_card_id.and_then(|id| group.position(id));
            if active.is_none() {
                group.active_card_id = group.cards.first().map(|card| card.id);
            }
        }
        let current_group_id = current_group_id
            .filter(|id| groups.iter().any(|group| group.id == *id))
            .unwrap_or(groups[0].id);
        Self {
            groups,
            current_group_id,
        }
    }

    pub fn groups(&self) -> &[RecentGroup] {
        &self.groups
    }

    pub fn current_group_id(&self) -> Uuid {
        self.current_group_id
    }

    pub fn current(&self) -> &RecentGroup {
        &self.groups[self.current_index()]
    }

    fn current_index(&self) -> usize {
        self.groups
            .iter()
            .position(|group| group.id == self.current_group_id)
            .unwrap_or(0)
    }

    fn current_mut(&mut self) -> &mut RecentGroup {
        let at = self.current_index();
        &mut self.groups[at]
    }

    pub fn card(&self, card_id: Uuid) -> Option<&RecentCard> {
        self.cards().find(|card| card.id == card_id)
    }

    fn cards(&self) -> impl Iterator<Item = &RecentCard> {
        self.groups.iter().flat_map(|group| &group.cards)
    }

    fn cards_mut(&mut self) -> impl Iterator<Item = &mut RecentCard> {
        self.groups.iter_mut().flat_map(|group| &mut group.cards)
    }

    fn group_index_of(&self, card_id: Uuid) -> Option<usize> {
        self.groups
            .iter()
            .position(|group| group.position(card_id).is_some())
    }

    /// Every leaf that has a card, each once.
    pub fn leaf_ids(&self) -> HashSet<Uuid> {
        self.cards().map(|card| card.leaf_id).collect()
    }

    /// Says which leaves the library can open now. See the module's notes.
    pub fn mark_reachable(&mut self, is_reachable: impl Fn(Uuid) -> bool) {
        for card in self.cards_mut() {
            card.reachable = is_reachable(card.leaf_id);
        }
    }

    // ── Reading ──────────────────────────────────────────────────────────

    /// A leaf is opened: it becomes the active card of the current group —
    /// the card it already has there, or a new one at the end. Never two
    /// cards for one leaf in a group.
    pub fn open(&mut self, leaf_id: Uuid, now: &str) -> Uuid {
        let group = self.current_mut();
        let id = match group.position_of_leaf(leaf_id) {
            Some(at) => {
                group.cards[at].opened_at = now.to_string();
                group.cards[at].id
            }
            None => {
                let card = RecentCard::new(leaf_id, now);
                let id = card.id;
                group.cards.push(card);
                id
            }
        };
        group.active_card_id = Some(id);
        id
    }

    /// The page turned from the leaf of `card_id` to `leaf_id`: the card
    /// follows. When the group already holds a card for that leaf, that one
    /// becomes active instead. A card closed meanwhile is opened again.
    ///
    /// The card is followed in its own group, which is not always the
    /// current one: switching groups does not move a page left open
    /// elsewhere into the new group.
    pub fn follow(&mut self, card_id: Uuid, leaf_id: Uuid, now: &str) -> Uuid {
        let Some(g) = self.group_index_of(card_id) else {
            return self.open(leaf_id, now);
        };
        let place_elsewhere = self.latest_place_in(leaf_id).cloned();
        let group = &mut self.groups[g];
        let followed = match group.position_of_leaf(leaf_id) {
            Some(at) => at,
            None => {
                let at = group.position(card_id).unwrap_or(0);
                let card = &mut group.cards[at];
                card.leaf_id = leaf_id;
                if card.place_in(leaf_id).is_none() {
                    card.set_place(leaf_id, place_elsewhere);
                }
                at
            }
        };
        group.cards[followed].opened_at = now.to_string();
        let id = group.cards[followed].id;
        group.active_card_id = Some(id);
        id
    }

    /// Where [`Self::follow`] would open the leaf, without following: a page
    /// being turned shows it before the reader has decided.
    pub fn place_ahead(&self, card_id: Uuid, leaf_id: Uuid) -> Option<ReadingPlace> {
        let mut turned = self.clone();
        let followed = turned.follow(card_id, leaf_id, "");
        turned.card(followed)?.place().cloned()
    }

    /// The place of a leaf in the card opened last, among those that
    /// remember one.
    fn latest_place_in(&self, leaf_id: Uuid) -> Option<&ReadingPlace> {
        self.cards()
            .filter_map(|card| Some((&card.opened_at, card.place_in(leaf_id)?)))
            .max_by(|a, b| a.0.cmp(b.0))
            .map(|(_, place)| place)
    }

    /// A page opened earlier is on screen again — the reader came back to
    /// its tab. It is the reading again if the current group knows it; if
    /// the group has another reading, that one stays. A group without a
    /// reading adopts the page.
    pub fn resume(&mut self, card_id: Uuid, leaf_id: Uuid, now: &str) -> Option<Uuid> {
        let group = self.current_mut();
        let known = group
            .position(card_id)
            .or_else(|| group.position_of_leaf(leaf_id));
        if let Some(at) = known {
            group.read(at, now);
            return group.active_card_id;
        }
        if group.active_card().is_none() {
            return Some(self.open(leaf_id, now));
        }
        None
    }

    /// Notes where the reader is in `leaf_id`; `None` at its top. A card
    /// closed meanwhile has nothing to note.
    pub fn set_place(&mut self, card_id: Uuid, leaf_id: Uuid, place: Option<ReadingPlace>) {
        if let Some(card) = self.cards_mut().find(|card| card.id == card_id) {
            card.set_place(leaf_id, place);
        }
    }

    pub fn activate(&mut self, card_id: Uuid, now: &str) {
        let group = self.current_mut();
        if let Some(at) = group.position(card_id) {
            group.read(at, now);
        }
    }

    // ── The cards of the current group ───────────────────────────────────

    /// Closing the active card names its neighbour — the next, else the
    /// previous — so that a group with cards always has a reading.
    pub fn close(&mut self, card_id: Uuid) {
        let group = self.current_mut();
        let Some(at) = group.position(card_id) else {
            return;
        };
        if group.active_card_id == Some(card_id) {
            let next = group.cards[at + 1..].iter().find(|card| card.reachable);
            let previous = group.cards[..at].iter().rev().find(|card| card.reachable);
            group.active_card_id = next.or(previous).map(|card| card.id);
        }
        group.cards.remove(at);
        if group.active_card_id.is_none() {
            group.active_card_id = group.first_card_id();
        }
    }

    /// Closes a selection, which can cover several groups.
    pub fn close_selection(&mut self, card_ids: &HashSet<Uuid>) {
        for group in &mut self.groups {
            group.take(card_ids);
        }
    }

    /// Closes, in every group, the cards whose time has come. The leaf being
    /// read (`reading`) keeps its card, and does not count as idle: its last
    /// opening may be long ago, the reader is still in it.
    ///
    /// Returns whether any card closed. One whose date cannot be read stays.
    pub fn expire(
        &mut self,
        expiry: RecentsExpiry,
        reading: Option<Uuid>,
        now: DateTime<Utc>,
    ) -> bool {
        let opened: Vec<(Uuid, DateTime<Utc>)> = self
            .cards()
            .filter(|card| !card.is_pinned && Some(card.leaf_id) != reading)
            .filter_map(|card| {
                let at = DateTime::parse_from_rfc3339(&card.opened_at).ok()?;
                Some((card.id, at.with_timezone(&Utc)))
            })
            .collect();
        // A subtraction, not `at + delay`: a delay of any length is safe.
        let is_past = |at: DateTime<Utc>, delay| now.signed_duration_since(at) >= delay;
        let expired: HashSet<Uuid> = opened
            .iter()
            .filter(|(_, at)| match expiry {
                RecentsExpiry::OpenedBefore(instant) => *at < instant,
                RecentsExpiry::EachIdle(delay) => is_past(*at, delay),
                RecentsExpiry::AllIdle(delay) => {
                    reading.is_none() && opened.iter().all(|(_, at)| is_past(*at, delay))
                }
                RecentsExpiry::AllAged(delay) => opened.iter().any(|(_, at)| is_past(*at, delay)),
            })
            .map(|(id, _)| *id)
            .collect();
        self.close_selection(&expired);
        !expired.is_empty()
    }

    pub fn close_all(&mut self) {
        let group = self.current_mut();
        group.cards.clear();
        group.active_card_id = None;
    }

    /// The pinned cards stay: pinning one says exactly that.
    pub fn close_others(&mut self, card_id: Uuid) {
        let group = self.current_mut();
        if group.position(card_id).is_none() {
            return;
        }
        group
            .cards
            .retain(|card| card.id == card_id || card.is_pinned);
        let active = group.active_card_id.and_then(|id| group.position(id));
        if active.is_none() {
            group.active_card_id = Some(card_id);
        }
    }

    /// In the group of the card, whichever it is.
    pub fn set_pinned(&mut self, card_id: Uuid, is_pinned: bool) {
        if let Some(card) = self.cards_mut().find(|card| card.id == card_id) {
            card.is_pinned = is_pinned;
        }
    }

    /// Drag and drop: the card takes the place `destination` among the cards
    /// the reader sees, counted once it has been taken out.
    pub fn move_to(&mut self, card_id: Uuid, destination: usize) {
        let group = self.current_mut();
        let Some(at) = group.position(card_id) else {
            return;
        };
        let before = group.cards.clone();
        let card = group.cards.remove(at);
        let mut visible = (0..group.cards.len()).filter(|i| group.cards[*i].reachable);
        let slot = visible.nth(destination).unwrap_or_else(|| {
            let last = group.cards.iter().rposition(|card| card.reachable);
            last.map_or(group.cards.len(), |last| last + 1)
        });
        group.cards.insert(slot, card);
        // Put back where it was, a card says nothing of the order.
        if group.cards != before {
            group.order = RecentOrder::ByHand;
        }
    }

    /// Chooses the order the current group keeps from now on.
    pub fn set_order(&mut self, order: RecentOrder) {
        self.current_mut().order = order;
    }

    /// Whether [`Recents::sort`] needs the rank of the leaves in the books.
    pub fn follows_books(&self) -> bool {
        self.groups
            .iter()
            .any(|group| group.order == RecentOrder::Book && group.cards.len() > 1)
    }

    /// Puts the cards of every group in the order it keeps. `book_rank`
    /// gives the rank of each leaf that is in a book; the others keep their
    /// order, after them.
    pub fn sort(&mut self, book_rank: &HashMap<Uuid, usize>) {
        for RecentGroup { order, cards, .. } in &mut self.groups {
            match order {
                RecentOrder::ByHand => continue,
                RecentOrder::LastOpened => cards.sort_by(|a, b| b.opened_at.cmp(&a.opened_at)),
                RecentOrder::Book => cards.sort_by_key(|card| {
                    book_rank.get(&card.leaf_id).copied().unwrap_or(usize::MAX)
                }),
            }
            cards.sort_by_key(|card| !card.is_pinned);
        }
    }

    // ── From one group to another ────────────────────────────────────────

    /// Moves a selection to a group. It can come from several groups; the
    /// cards already there do not move, the others arrive at the end, in the
    /// order of the groups and then their own. The current group stays.
    ///
    /// A leaf that already has a card in the destination keeps that one. It
    /// takes the place of the arriving card when that was read last.
    pub fn move_to_group(&mut self, card_ids: &HashSet<Uuid>, group_id: Uuid) {
        let Some(destination) = self.groups.iter().position(|g| g.id == group_id) else {
            return;
        };
        let mut moving = Vec::new();
        for (at, group) in self.groups.iter_mut().enumerate() {
            if at != destination {
                moving.extend(group.take(card_ids));
            }
        }
        self.groups[destination].receive(moving);
    }

    /// Puts a second card on the same leaves in another group, at the same
    /// places: two groups can read one leaf at two places. A leaf has one
    /// card in a group, so the ones already there gain nothing.
    pub fn duplicate_to_group(&mut self, card_ids: &HashSet<Uuid>, group_id: Uuid, now: &str) {
        let copies: Vec<_> = self
            .cards()
            .filter(|card| card_ids.contains(&card.id))
            .map(|card| RecentCard {
                id: Uuid::new_v4(),
                opened_at: now.to_string(),
                is_pinned: false,
                ..card.clone()
            })
            .collect();
        if let Some(group) = self.groups.iter_mut().find(|g| g.id == group_id) {
            let absent = copies
                .into_iter()
                .filter(|copy| group.position_of_leaf(copy.leaf_id).is_none())
                .collect::<Vec<_>>();
            group.receive(absent);
        }
    }

    // ── The groups ───────────────────────────────────────────────────────

    /// A new, empty group, which becomes the current one. An empty name is
    /// refused: it is the main group's.
    pub fn add_group(&mut self, name: &str, now: &str) -> Option<Uuid> {
        let added = self.add_group_aside(name, now)?;
        self.current_group_id = added;
        Some(added)
    }

    /// The same, without leaving the current group.
    pub fn add_group_aside(&mut self, name: &str, now: &str) -> Option<Uuid> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let group = RecentGroup::new(name, now);
        let id = group.id;
        self.groups.push(group);
        Some(id)
    }

    pub fn select_group(&mut self, group_id: Uuid) {
        if self.groups.iter().any(|group| group.id == group_id) {
            self.current_group_id = group_id;
        }
    }

    /// The main group has no name to change.
    pub fn rename_group(&mut self, group_id: Uuid, name: &str) {
        let name = name.trim();
        let group = self.groups.iter_mut().find(|group| group.id == group_id);
        if let Some(group) = group.filter(|group| !group.is_main() && !name.is_empty()) {
            group.name = name.to_string();
        }
    }

    /// Reorders the groups the way a SwiftUI list asks for it: `destination`
    /// counts the rows as they are before the move. The main group stays
    /// first whatever is asked.
    pub fn move_groups(&mut self, from: &[usize], destination: usize) {
        let moved: HashSet<usize> = from
            .iter()
            .copied()
            .filter(|at| *at < self.groups.len())
            .collect();
        let before = moved.iter().filter(|at| **at < destination).count();
        let mut moving = Vec::new();
        let mut staying = Vec::new();
        for (at, group) in self.groups.drain(..).enumerate() {
            if moved.contains(&at) {
                moving.push(group);
            } else {
                staying.push(group);
            }
        }
        let slot = (destination - before).min(staying.len());
        staying.splice(slot..slot, moving);
        if let Some(main) = staying.iter().position(RecentGroup::is_main) {
            let main = staying.remove(main);
            staying.insert(0, main);
        }
        self.groups = staying;
    }

    /// The main group cannot be deleted: a leaf opened anywhere needs a
    /// place to land. Deleting the current group leads back to it.
    pub fn delete_group(&mut self, group_id: Uuid) {
        self.groups
            .retain(|group| group.is_main() || group.id != group_id);
        if !self.groups.iter().any(|g| g.id == self.current_group_id) {
            self.current_group_id = self.groups[0].id;
        }
    }

    // ── What the library lost ────────────────────────────────────────────

    /// Drops the cards of leaves deleted for good. Returns whether any was.
    pub fn forget_leaves(&mut self, is_gone: impl Fn(Uuid) -> bool) -> bool {
        let gone: HashSet<Uuid> = self
            .cards()
            .filter(|card| is_gone(card.leaf_id))
            .map(|card| card.id)
            .collect();
        self.close_selection(&gone);
        !gone.is_empty()
    }
}
