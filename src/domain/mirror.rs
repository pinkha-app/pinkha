//! What one device shows, brought to the others: the Desk, the places in
//! its leaves, the sort choices and the settings, as named values.
//!
//! Each device keeps a state of its own and only ever writes that one, so
//! two devices never write the same file. Merging is per name, last change
//! wins, with one rule for the first meeting: a device that has never read
//! the reference device (the iPhone) cannot win over it. There it becomes its
//! mirror — what the reference never set, it forgets.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// One value, and when it was last changed by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub value: String,
    /// Milliseconds since 1970; 0 for what was there before the first
    /// meeting.
    pub at: i64,
    /// Made on the reference device, which wins a tie.
    #[serde(default)]
    pub from_reference: bool,
}

impl Entry {
    fn beats(&self, other: &Entry) -> bool {
        (self.at, self.from_reference) > (other.at, other.from_reference)
    }
}

/// What a device last knew, its own changes and the others'.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceState {
    pub device: String,
    #[serde(default)]
    pub is_reference: bool,
    #[serde(default)]
    pub has_met_reference: bool,
    pub entries: BTreeMap<String, Entry>,
}

/// This device, now.
#[derive(Debug, Clone, Copy)]
pub struct Here<'a> {
    pub device: &'a str,
    pub is_reference: bool,
    pub now: i64,
}

/// The device's state once its own changes are noted and the others' are
/// taken in.
///
/// `local` is what the device shows. A name it lacks is one it never set:
/// it takes the others' value rather than erasing it. On the first meeting,
/// a name of `local` missing from the result is one the reference never set.
pub fn merge(
    local: &BTreeMap<String, String>,
    own: Option<&DeviceState>,
    others: &[DeviceState],
    here: Here<'_>,
) -> DeviceState {
    let met = here.is_reference || own.is_some_and(|state| state.has_met_reference);
    let mut entries = own.map(|state| state.entries.clone()).unwrap_or_default();

    for (name, value) in local {
        if entries.get(name).is_some_and(|known| &known.value == value) {
            continue;
        }
        let at = if own.is_some() && met { here.now } else { 0 };
        entries.insert(
            name.clone(),
            Entry {
                value: value.clone(),
                at,
                from_reference: here.is_reference,
            },
        );
    }

    let references: Vec<&DeviceState> = others.iter().filter(|other| other.is_reference).collect();
    if !met && !references.is_empty() {
        entries.retain(|name, _| {
            references
                .iter()
                .any(|reference| reference.entries.contains_key(name))
        });
    }

    for other in others {
        // The reference takes nothing from a device that never read it.
        if here.is_reference && !other.has_met_reference {
            continue;
        }
        for (name, theirs) in &other.entries {
            if entries.get(name).is_none_or(|mine| theirs.beats(mine)) {
                entries.insert(name.clone(), theirs.clone());
            }
        }
    }

    DeviceState {
        device: here.device.to_string(),
        is_reference: here.is_reference,
        has_met_reference: met || !references.is_empty(),
        entries,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    fn phone(now: i64) -> Here<'static> {
        Here {
            device: "phone",
            is_reference: true,
            now,
        }
    }

    fn mac(now: i64) -> Here<'static> {
        Here {
            device: "mac",
            is_reference: false,
            now,
        }
    }

    fn value<'a>(state: &'a DeviceState, name: &str) -> &'a str {
        &state.entries[name].value
    }

    #[test]
    fn on_the_first_meeting_the_phone_wins() {
        let on_phone = merge(&values(&[("sort", "title")]), None, &[], phone(100));
        let on_mac = merge(
            &values(&[("sort", "date")]),
            None,
            std::slice::from_ref(&on_phone),
            mac(200),
        );

        assert_eq!(value(&on_mac, "sort"), "title");
        assert!(on_mac.has_met_reference);
    }

    #[test]
    fn a_mac_that_published_alone_still_yields_to_the_phone() {
        let alone = merge(&values(&[("sort", "date")]), None, &[], mac(100));
        // Changed on the Mac before the phone ever published.
        let changed = merge(&values(&[("sort", "manual")]), Some(&alone), &[], mac(200));
        let on_phone = merge(&values(&[("sort", "title")]), None, &[], phone(300));

        let met = merge(
            &values(&[("sort", "manual")]),
            Some(&changed),
            std::slice::from_ref(&on_phone),
            mac(400),
        );

        assert_eq!(value(&met, "sort"), "title");
    }

    #[test]
    fn what_the_phone_never_set_is_forgotten_by_the_mac_and_never_imposed() {
        let mac_values = values(&[("sort", "date"), ("accent", "pink")]);
        let alone = merge(&mac_values, None, &[], mac(100));
        // The phone shows its own default accent: it has no value for it.
        let on_phone = merge(
            &values(&[("sort", "title")]),
            None,
            std::slice::from_ref(&alone),
            phone(200),
        );
        assert!(!on_phone.entries.contains_key("accent"));

        let met = merge(
            &mac_values,
            Some(&alone),
            std::slice::from_ref(&on_phone),
            mac(300),
        );

        assert!(!met.entries.contains_key("accent"));
    }

    #[test]
    fn after_meeting_the_last_change_wins_either_way() {
        let on_phone = merge(&values(&[("sort", "title")]), None, &[], phone(100));
        let on_mac = merge(
            &values(&[("sort", "title")]),
            None,
            std::slice::from_ref(&on_phone),
            mac(200),
        );

        let mac_changes = merge(
            &values(&[("sort", "date")]),
            Some(&on_mac),
            std::slice::from_ref(&on_phone),
            mac(300),
        );
        let phone_takes_it = merge(
            &values(&[("sort", "title")]),
            Some(&on_phone),
            std::slice::from_ref(&mac_changes),
            phone(400),
        );
        assert_eq!(value(&phone_takes_it, "sort"), "date");

        let phone_changes = merge(
            &values(&[("sort", "manual")]),
            Some(&phone_takes_it),
            std::slice::from_ref(&mac_changes),
            phone(500),
        );
        let mac_takes_it = merge(
            &values(&[("sort", "date")]),
            Some(&mac_changes),
            std::slice::from_ref(&phone_changes),
            mac(600),
        );
        assert_eq!(value(&mac_takes_it, "sort"), "manual");
    }

    #[test]
    fn an_untouched_value_never_overrides_a_newer_one() {
        let on_phone = merge(&values(&[("accent", "pink")]), None, &[], phone(100));
        let on_mac = merge(
            &values(&[]),
            None,
            std::slice::from_ref(&on_phone),
            mac(200),
        );
        let phone_changes = merge(
            &values(&[("accent", "blue")]),
            Some(&on_phone),
            std::slice::from_ref(&on_mac),
            phone(300),
        );
        // The Mac wakes with the value it was given, much later.
        let on_mac_later = merge(
            &values(&[("accent", "pink")]),
            Some(&on_mac),
            std::slice::from_ref(&phone_changes),
            mac(9_000),
        );

        assert_eq!(value(&on_mac_later, "accent"), "blue");
    }

    #[test]
    fn a_name_one_device_never_set_reaches_it() {
        let on_phone = merge(&values(&[("desk", "cards")]), None, &[], phone(100));
        let on_mac = merge(
            &values(&[]),
            None,
            std::slice::from_ref(&on_phone),
            mac(200),
        );

        assert_eq!(value(&on_mac, "desk"), "cards");
    }
}
