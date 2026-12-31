//! The exchange between devices, on the [`PinkhaApi`] facade.

use std::collections::{BTreeMap, HashMap};

use crate::application::mirror_use_cases;
use crate::domain::mirror::Here;

use super::validation::{MAX_JSON_BYTES, parse_uuid};
use super::{PinkhaApi, PinkhaError};

/// What the app must take in after an exchange.
#[derive(Debug, Default)]
pub struct MirrorFfi {
    pub preferences: HashMap<String, String>,
    /// Those to remove, so that the default shows as on the iPhone.
    pub forgotten_preferences: Vec<String>,
    /// The Desk or a place in it changed: read the Recents again.
    pub desk_changed: bool,
}

impl PinkhaApi {
    /// Exchanges the Desk, the places and `preferences` with the other
    /// devices, through the library in files. The classic library has no
    /// other device: nothing happens.
    ///
    /// `is_reference` is true on the iPhone: what a device had before it
    /// first met it never wins over it.
    pub fn mirror_devices(
        &self,
        device_id: String,
        is_reference: bool,
        preferences: HashMap<String, String>,
    ) -> Result<MirrorFfi, PinkhaError> {
        // It names a file: nothing but an identifier gets that far.
        parse_uuid(&device_id)?;
        if !self.is_vault() {
            return Ok(MirrorFfi::default());
        }
        if preferences
            .values()
            .any(|value| value.len() > MAX_JSON_BYTES)
        {
            return Err(PinkhaError::InvalidOperation {
                detail: "a preference is too large".to_string(),
            });
        }
        let store = self.vault()?;
        let local: BTreeMap<String, String> = preferences.into_iter().collect();
        let here = Here {
            device: &device_id,
            is_reference,
            now: chrono::Utc::now().timestamp_millis(),
        };
        let outcome =
            self.with_recents(|recents| mirror_use_cases::mirror(store, recents, &local, here))?;
        Ok(MirrorFfi {
            preferences: outcome.preferences.into_iter().collect(),
            forgotten_preferences: outcome.forgotten_preferences,
            desk_changed: outcome.desk_changed,
        })
    }
}
