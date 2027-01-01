//! What a close or a deletion took off the Desk, and how it comes back.

use std::collections::HashSet;

use uuid::Uuid;

use super::{RecentGroup, Recents};

/// The cards and groups that left in one change.
///
/// Undoing puts back what left, rather than the Desk as it was: what the
/// reader did since then — a leaf opened, a card moved — stays.
#[derive(Debug, Clone, PartialEq)]
pub struct RecentsRemoval {
    before: Recents,
    after: Recents,
    closed: HashSet<Uuid>,
    deleted_groups: HashSet<Uuid>,
}

impl RecentsRemoval {
    /// `None` when nothing the reader could see has left.
    pub fn between(before: Recents, after: &Recents) -> Option<Self> {
        let kept: HashSet<Uuid> = after.cards().map(|card| card.id).collect();
        let kept_groups: HashSet<Uuid> = after.groups().iter().map(|group| group.id).collect();
        let removal = Self {
            closed: before
                .cards()
                .map(|card| card.id)
                .filter(|id| !kept.contains(id))
                .collect(),
            deleted_groups: before
                .groups()
                .iter()
                .map(|group| group.id)
                .filter(|id| !kept_groups.contains(id))
                .collect(),
            before,
            after: after.clone(),
        };
        (removal.closed_count() > 0 || !removal.deleted_groups.is_empty()).then_some(removal)
    }

    /// The cards the reader saw leave.
    pub fn closed_count(&self) -> usize {
        self.before
            .cards()
            .filter(|card| card.reachable && self.closed.contains(&card.id))
            .count()
    }

    pub fn deleted_group(&self) -> Option<&RecentGroup> {
        self.before
            .groups()
            .iter()
            .find(|group| self.deleted_groups.contains(&group.id))
    }
}

impl Recents {
    /// Puts back what `removal` took, where it was. A leaf opened again
    /// meanwhile keeps its new card. The reading and the current group come
    /// back too, unless the reader chose others since.
    pub fn reopen(&mut self, removal: &RecentsRemoval) {
        for (rank, group) in removal.before.groups().iter().enumerate() {
            if removal.deleted_groups.contains(&group.id) {
                if !self.groups.iter().any(|here| here.id == group.id) {
                    self.groups
                        .insert(rank.min(self.groups.len()), group.clone());
                }
                continue;
            }
            let Some(here) = self.groups.iter_mut().find(|here| here.id == group.id) else {
                continue;
            };
            for (place, card) in group.cards.iter().enumerate() {
                let is_back = removal.closed.contains(&card.id)
                    && here.position(card.id).is_none()
                    && here.position_of_leaf(card.leaf_id).is_none();
                if is_back {
                    here.cards.insert(place.min(here.cards.len()), card.clone());
                }
            }
            let left_with = removal
                .after
                .groups()
                .iter()
                .find(|after| after.id == group.id)
                .and_then(|after| after.active_card_id);
            if here.active_card_id == left_with
                && let Some(active) = group.active_card_id
                && here.position(active).is_some()
            {
                here.active_card_id = Some(active);
            }
        }
        if self.current_group_id == removal.after.current_group_id {
            self.select_group(removal.before.current_group_id);
        }
    }
}
