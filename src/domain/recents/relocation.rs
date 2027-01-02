//! Cards sent to a group the reader does not see, and how they come back.

use std::collections::HashSet;

use uuid::Uuid;

use super::{RecentCard, RecentGroup, Recents};

/// The cards that left their group for `destination` in one change.
///
/// Undoing moves back what moved, rather than putting the Desk back as it was:
/// what the reader did since then stays.
#[derive(Debug, Clone, PartialEq)]
pub struct RecentsRelocation {
    before: Recents,
    after: Recents,
    destination: Uuid,
    moved: HashSet<Uuid>,
}

impl RecentsRelocation {
    /// `None` when nothing moved, or when `destination` is the group on
    /// screen: the reader then sees the cards arrive.
    pub fn between(before: Recents, after: &Recents, destination: Uuid) -> Option<Self> {
        if after.current_group_id == destination {
            return None;
        }
        let moved: HashSet<Uuid> = before
            .groups()
            .iter()
            .filter(|group| group.id != destination)
            .flat_map(|group| {
                let stayed = find(after, group.id);
                group.cards.iter().filter(move |card| {
                    stayed.is_none_or(|stayed| stayed.position(card.id).is_none())
                })
            })
            .map(|card| card.id)
            .collect();
        let relocation = Self {
            before,
            after: after.clone(),
            destination,
            moved,
        };
        (relocation.moved_count() > 0).then_some(relocation)
    }

    pub fn destination(&self) -> Uuid {
        self.destination
    }

    /// The cards the reader saw leave.
    pub fn moved_count(&self) -> usize {
        self.before
            .cards()
            .filter(|card| card.reachable && self.moved.contains(&card.id))
            .count()
    }
}

fn find(recents: &Recents, group_id: Uuid) -> Option<&RecentGroup> {
    recents.groups().iter().find(|group| group.id == group_id)
}

fn card_of_leaf(group: Option<&RecentGroup>, leaf_id: Uuid) -> Option<&RecentCard> {
    group.and_then(|group| group.cards.iter().find(|card| card.leaf_id == leaf_id))
}

impl Recents {
    /// Sends back the cards `relocation` moved, where they were.
    ///
    /// A card moved on or closed since stays so, and so does one whose group
    /// is gone or has another card for its leaf by now.
    pub fn send_back(&mut self, relocation: &RecentsRelocation) {
        let destination = relocation.destination;
        self.restore_merged(relocation);
        for group in relocation.before.groups() {
            if group.id == destination {
                continue;
            }
            for (place, card) in group.cards.iter().enumerate() {
                if !relocation.moved.contains(&card.id) {
                    continue;
                }
                let Some(returning) = self.returning(relocation, card) else {
                    continue;
                };
                let Some(origin) = self.groups.iter_mut().find(|here| here.id == group.id) else {
                    continue;
                };
                if origin.position_of_leaf(returning.leaf_id).is_some() {
                    continue;
                }
                let taken = HashSet::from([returning.id]);
                origin
                    .cards
                    .insert(place.min(origin.cards.len()), returning);
                if let Some(there) = self.groups.iter_mut().find(|g| g.id == destination) {
                    there.take(&taken);
                }
            }
            self.restore_reading(relocation, group);
        }
        self.drop_group_made_for(relocation);
    }

    /// The card to put back: as it is now in the destination, or as it was
    /// when the destination already had a card for its leaf and kept that one.
    fn returning(&self, relocation: &RecentsRelocation, card: &RecentCard) -> Option<RecentCard> {
        let here = find(self, relocation.destination)
            .and_then(|group| group.cards.iter().find(|here| here.id == card.id));
        if let Some(here) = here {
            return Some(here.clone());
        }
        let was_merged = relocation.after.cards().all(|after| after.id != card.id);
        was_merged.then(|| card.clone())
    }

    /// A card the destination already had took the place of the arriving one:
    /// it gets its own back, unless the leaf was read there since.
    fn restore_merged(&mut self, relocation: &RecentsRelocation) {
        let destination = relocation.destination;
        let before = find(&relocation.before, destination);
        let after = find(&relocation.after, destination);
        let Some(here) = self.groups.iter_mut().find(|g| g.id == destination) else {
            return;
        };
        for card in &mut here.cards {
            let (Some(old), Some(new)) = (
                card_of_leaf(before, card.leaf_id),
                card_of_leaf(after, card.leaf_id),
            ) else {
                continue;
            };
            if old != new && card == new {
                *card = old.clone();
            }
        }
    }

    fn restore_reading(&mut self, relocation: &RecentsRelocation, group: &RecentGroup) {
        let left_with = find(&relocation.after, group.id).and_then(|after| after.active_card_id);
        let Some(here) = self.groups.iter_mut().find(|here| here.id == group.id) else {
            return;
        };
        if here.active_card_id == left_with
            && let Some(active) = group.active_card_id
            && here.position(active).is_some()
        {
            here.active_card_id = Some(active);
        }
    }

    /// A group made to receive the cards leaves with them.
    fn drop_group_made_for(&mut self, relocation: &RecentsRelocation) {
        let destination = relocation.destination;
        let was_made = find(&relocation.before, destination).is_none();
        if was_made && find(self, destination).is_some_and(|group| group.cards.is_empty()) {
            // A reader who went there since is led back to where they were.
            if self.current_group_id == destination {
                self.select_group(relocation.before.current_group_id);
            }
            self.delete_group(destination);
        }
    }
}
