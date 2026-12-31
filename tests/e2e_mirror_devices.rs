//! End to end: an iPhone and a Mac, two APIs on one library folder, each
//! with its own Desk file, as through iCloud Drive.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pinkha::ffi::LocalVaultFiles;
use pinkha::infrastructure::vault::store::StdFileSystem;
use pinkha::{PinkhaApi, PinkhaError};
use uuid::Uuid;

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Device {
    api: PinkhaApi,
    id: String,
    is_phone: bool,
}

impl Device {
    fn open(root: &Path, desks: &Path, is_phone: bool) -> Self {
        let id = Uuid::new_v4().to_string();
        let api = PinkhaApi::open_vault(
            Arc::new(LocalVaultFiles::new(StdFileSystem::with_trash_folder(
                root.join("library"),
                root.join("trash"),
            ))),
            ":memory:".into(),
            root.join("cache").to_string_lossy().into_owned(),
        )
        .expect("open");
        let desk = desks.join(format!("{id}.db"));
        api.open_recents(desk.to_string_lossy().into_owned())
            .expect("desk");
        Self { api, id, is_phone }
    }

    fn exchange(&self, preferences: &[(&str, &str)]) -> pinkha::MirrorFfi {
        let preferences: HashMap<String, String> = preferences
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        self.api
            .mirror_devices(self.id.clone(), self.is_phone, preferences)
            .expect("exchange")
    }

    fn open_leaves(&self) -> Vec<String> {
        self.api.recents().expect("recents").groups[0]
            .cards
            .iter()
            .map(|card| card.leaf.id.clone())
            .collect()
    }
}

#[test]
fn the_mac_shows_the_phones_desk_and_sort_and_the_library_stays_clean() {
    let root = std::env::temp_dir().join(format!("pinkha-mirror-{}", Uuid::new_v4()));
    let folder = Folder(root.clone());
    std::fs::create_dir_all(folder.0.join("library")).expect("folder");

    let phone = Device::open(&root, &root, true);
    let leaf = phone.api.create_leaf("Lisbon".into()).expect("leaf");
    phone.api.open_recent(leaf.clone()).expect("open");
    phone.exchange(&[("leaves.sortKey", "title")]);

    let mac = Device::open(&root, &root, false);
    let outcome = mac.exchange(&[("leaves.sortKey", "updatedAt")]);

    assert!(outcome.desk_changed);
    assert_eq!(outcome.preferences["leaves.sortKey"], "title");
    assert_eq!(mac.open_leaves(), vec![leaf]);
    // The devices' files are not leaves, and make no shelf.
    mac.api.refresh_vault(None).expect("refresh");
    assert_eq!(mac.api.list_leaves().expect("leaves").len(), 1);
    assert!(mac.api.list_shelves().expect("shelves").is_empty());
}

#[test]
fn only_an_identifier_names_a_device() {
    let root = std::env::temp_dir().join(format!("pinkha-mirror-{}", Uuid::new_v4()));
    let folder = Folder(root.clone());
    std::fs::create_dir_all(folder.0.join("library")).expect("folder");
    let phone = Device::open(&root, &root, true);

    let refused = phone
        .api
        .mirror_devices("../escape".into(), true, HashMap::new());

    assert!(matches!(refused, Err(PinkhaError::InvalidOperation { .. })));
}
