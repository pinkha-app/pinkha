//! Bringing the Desk and the preferences of one device to the others,
//! through a folder of the library where each device writes its own file.
//!
//! The merge rules live in [`crate::domain::mirror`]; here the Desk becomes
//! named values and back.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::application::recents_repository::RecentsRepository;
use crate::domain::mirror::{self, DeviceState, Here};
use crate::domain::recents::{ReadingPlace, RecentCard, RecentGroup, RecentOrder, Recents};

const DESK: &str = "desk";
const PLACE: &str = "place:";
const PREFERENCE: &str = "preference:";
const SET_ASIDE: &str = ".set-aside";
/// What a card scrolled back to the top of its leaf has for a place.
const AT_THE_TOP: &str = "null";

/// Where the devices' files are.
pub trait MirrorFiles {
    /// Every file that can be read now, `(name without extension, text)`.
    /// One still in iCloud is left out, and read another time.
    fn read_all(&self) -> Result<Vec<(String, String)>, PinkhaError>;
    fn write(&self, name: &str, contents: &str) -> Result<(), PinkhaError>;
}

/// The Recents, held only while their database is read and written — never
/// while a file of the devices is: one in iCloud can take seconds, and the
/// screen asks for the Recents on its main thread.
pub trait HeldRecents {
    fn hold<T>(
        &self,
        work: impl FnOnce(&dyn RecentsRepository) -> Result<T, PinkhaError>,
    ) -> Result<T, PinkhaError>;
}

/// What the device must take in.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct MirrorOutcome {
    /// The preferences that changed elsewhere.
    pub preferences: BTreeMap<String, String>,
    /// Those the reference device never set, to forget on the first meeting.
    pub forgotten_preferences: Vec<String>,
    /// The Desk or a place in it changed: read it again.
    pub desk_changed: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct Desk {
    current_group_id: Uuid,
    groups: Vec<Group>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Group {
    id: Uuid,
    name: String,
    created_at: String,
    active_card_id: Option<Uuid>,
    order: RecentOrder,
    cards: Vec<Card>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Card {
    id: Uuid,
    leaf_id: Uuid,
    opened_at: String,
    is_pinned: bool,
}

/// Exchanges with the other devices: notes what changed here, takes what
/// changed there, and saves this device's file.
pub fn mirror(
    files: &dyn MirrorFiles,
    recents: &impl HeldRecents,
    preferences: &BTreeMap<String, String>,
    here: Here<'_>,
) -> Result<MirrorOutcome, PinkhaError> {
    let (own, others) = read_states(files, here.device)?;
    set_desk_aside(files, recents, own.as_ref(), &others, here)?;
    let (state, outcome) =
        recents.hold(|store| exchange(store, own.as_ref(), &others, preferences, here))?;
    if own.as_ref() != Some(&state) {
        files.write(here.device, &serde_json::to_string(&state)?)?;
    }
    Ok(outcome)
}

/// This device's file, and the other devices'.
fn read_states(
    files: &dyn MirrorFiles,
    device: &str,
) -> Result<(Option<DeviceState>, Vec<DeviceState>), PinkhaError> {
    let mut own = None;
    let mut others = Vec::new();
    for (name, text) in files.read_all()? {
        if name.ends_with(SET_ASIDE) {
            continue;
        }
        // A file half-written by another app, or from a later Pinkha, is
        // passed over rather than stopping the exchange.
        let Ok(state) = serde_json::from_str::<DeviceState>(&text) else {
            continue;
        };
        if name == device {
            own = Some(state);
        } else {
            others.push(state);
        }
    }
    Ok((own, others))
}

/// Keeps the Desk a first meeting is about to replace, before it does.
fn set_desk_aside(
    files: &dyn MirrorFiles,
    recents: &impl HeldRecents,
    own: Option<&DeviceState>,
    others: &[DeviceState],
    here: Here<'_>,
) -> Result<(), PinkhaError> {
    if here.is_reference || own.is_some_and(|state| state.has_met_reference) {
        return Ok(());
    }
    let Some(theirs) = others
        .iter()
        .find(|other| other.is_reference)
        .and_then(|reference| reference.entries.get(DESK))
    else {
        return Ok(());
    };
    let mine = serde_json::to_string(&Desk::of(&recents.hold(|store| store.load())?))?;
    if theirs.value != mine {
        files.write(&format!("{}{SET_ASIDE}", here.device), &mine)?;
    }
    Ok(())
}

/// Merges and saves what the Recents take in: this device's new state, and
/// what the app must take in.
fn exchange(
    recents: &dyn RecentsRepository,
    own: Option<&DeviceState>,
    others: &[DeviceState],
    preferences: &BTreeMap<String, String>,
    here: Here<'_>,
) -> Result<(DeviceState, MirrorOutcome), PinkhaError> {
    let held = recents.load()?;
    let mut local = places_of(&held, own)?;
    local.insert(DESK.to_string(), serde_json::to_string(&Desk::of(&held))?);
    for (name, value) in preferences {
        local.insert(format!("{PREFERENCE}{name}"), value.clone());
    }

    let mut state = mirror::merge(&local, own, others, here);
    let mut outcome = MirrorOutcome {
        forgotten_preferences: preferences
            .keys()
            .filter(|name| !state.entries.contains_key(&format!("{PREFERENCE}{name}")))
            .cloned()
            .collect(),
        ..MirrorOutcome::default()
    };
    for (name, entry) in &state.entries {
        let changed = local.get(name) != Some(&entry.value);
        if let Some(preference) = name.strip_prefix(PREFERENCE) {
            if changed {
                outcome
                    .preferences
                    .insert(preference.to_string(), entry.value.clone());
            }
        } else if changed {
            outcome.desk_changed = true;
        }
    }

    if outcome.desk_changed
        && let Some(entry) = state.entries.get(DESK)
        && let Ok(taken) = serde_json::from_str::<Desk>(&entry.value)
    {
        let restored = taken.into_recents(&state, &now_text(here.now))?;
        recents.save(&restored)?;
        forget_closed_places(&mut state, &restored);
    } else {
        forget_closed_places(&mut state, &held);
    }
    Ok((state, outcome))
}

fn now_text(millis: i64) -> String {
    chrono::DateTime::from_timestamp_millis(millis)
        .unwrap_or_default()
        .to_rfc3339()
}

fn place_name(card: Uuid, leaf: Uuid) -> String {
    format!("{PLACE}{card}:{leaf}")
}

/// Every place the Desk holds. A card that had one and is now at the top
/// says so, or the others would bring the old place back.
fn places_of(
    recents: &Recents,
    own: Option<&DeviceState>,
) -> Result<BTreeMap<String, String>, PinkhaError> {
    let mut places = BTreeMap::new();
    for card in recents.groups().iter().flat_map(|group| &group.cards) {
        let current = place_name(card.id, card.leaf_id);
        if own.is_some_and(|state| state.entries.contains_key(&current)) {
            places.insert(current, AT_THE_TOP.to_string());
        }
        for (leaf, place) in card.places() {
            places.insert(place_name(card.id, *leaf), serde_json::to_string(place)?);
        }
    }
    Ok(places)
}

fn forget_closed_places(state: &mut DeviceState, recents: &Recents) {
    let cards: Vec<String> = recents
        .groups()
        .iter()
        .flat_map(|group| &group.cards)
        .map(|card| format!("{PLACE}{}:", card.id))
        .collect();
    state.entries.retain(|name, _| {
        !name.starts_with(PLACE) || cards.iter().any(|card| name.starts_with(card))
    });
}

impl Desk {
    fn of(recents: &Recents) -> Self {
        Self {
            current_group_id: recents.current_group_id(),
            groups: recents
                .groups()
                .iter()
                .map(|group| Group {
                    id: group.id,
                    name: group.name.clone(),
                    // The main group is made anew at each first launch: its
                    // date would read as a change.
                    created_at: if group.is_main() {
                        String::new()
                    } else {
                        group.created_at.clone()
                    },
                    active_card_id: group.active_card_id,
                    order: group.order,
                    cards: group
                        .cards
                        .iter()
                        .map(|card| Card {
                            id: card.id,
                            leaf_id: card.leaf_id,
                            opened_at: card.opened_at.clone(),
                            is_pinned: card.is_pinned,
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    fn into_recents(self, state: &DeviceState, now: &str) -> Result<Recents, PinkhaError> {
        let groups = self
            .groups
            .into_iter()
            .map(|group| RecentGroup {
                id: group.id,
                name: group.name,
                created_at: if group.created_at.is_empty() {
                    now.to_string()
                } else {
                    group.created_at
                },
                active_card_id: group.active_card_id,
                order: group.order,
                cards: group
                    .cards
                    .into_iter()
                    .map(|card| {
                        let places = places_for(state, card.id);
                        RecentCard::restored(
                            card.id,
                            card.leaf_id,
                            card.opened_at,
                            card.is_pinned,
                            places,
                        )
                    })
                    .collect(),
            })
            .collect();
        Ok(Recents::restored(groups, Some(self.current_group_id), now))
    }
}

/// A card's places, the last one changed last.
fn places_for(state: &DeviceState, card: Uuid) -> Vec<(Uuid, ReadingPlace)> {
    let prefix = format!("{PLACE}{card}:");
    let mut found: Vec<(i64, Uuid, ReadingPlace)> = state
        .entries
        .iter()
        .filter_map(|(name, entry)| {
            let leaf = Uuid::parse_str(name.strip_prefix(&prefix)?).ok()?;
            let place = serde_json::from_str::<Option<ReadingPlace>>(&entry.value).ok()??;
            Some((entry.at, leaf, place))
        })
        .collect();
    found.sort_by_key(|(at, ..)| *at);
    found
        .into_iter()
        .map(|(_, leaf, place)| (leaf, place))
        .collect()
}

#[cfg(test)]
#[path = "mirror_use_cases_tests.rs"]
mod tests;
