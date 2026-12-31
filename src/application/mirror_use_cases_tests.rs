use std::cell::RefCell;
use std::sync::Mutex;

use super::*;
use crate::infrastructure::sqlite_recents_store::SqliteRecentsStore;

#[derive(Default)]
struct Folder(RefCell<BTreeMap<String, String>>);

impl MirrorFiles for Folder {
    fn read_all(&self) -> Result<Vec<(String, String)>, PinkhaError> {
        Ok(self.0.borrow().clone().into_iter().collect())
    }

    fn write(&self, name: &str, contents: &str) -> Result<(), PinkhaError> {
        self.0
            .borrow_mut()
            .insert(name.to_string(), contents.to_string());
        Ok(())
    }
}

impl HeldRecents for Mutex<SqliteRecentsStore> {
    fn hold<T>(
        &self,
        work: impl FnOnce(&dyn RecentsRepository) -> Result<T, PinkhaError>,
    ) -> Result<T, PinkhaError> {
        work(&*self.lock().expect("desk"))
    }
}

/// A folder that fails the exchange if a file is touched while the Desk is
/// held: the screen would wait as long as iCloud takes.
struct Watching<'a> {
    folder: &'a Folder,
    desk: &'a Mutex<SqliteRecentsStore>,
}

impl MirrorFiles for Watching<'_> {
    fn read_all(&self) -> Result<Vec<(String, String)>, PinkhaError> {
        assert!(self.desk.try_lock().is_ok(), "read with the Desk held");
        self.folder.read_all()
    }

    fn write(&self, name: &str, contents: &str) -> Result<(), PinkhaError> {
        assert!(
            self.desk.try_lock().is_ok(),
            "{name} written with the Desk held"
        );
        self.folder.write(name, contents)
    }
}

struct Device {
    name: &'static str,
    is_reference: bool,
    desk: Mutex<SqliteRecentsStore>,
    preferences: BTreeMap<String, String>,
}

impl Device {
    fn new(name: &'static str, is_reference: bool) -> Self {
        Self {
            name,
            is_reference,
            desk: Mutex::new(SqliteRecentsStore::new(":memory:").expect("store")),
            preferences: BTreeMap::new(),
        }
    }

    fn open(&self, leaf: Uuid, now: i64) -> Uuid {
        let desk = self.desk.lock().expect("desk");
        let mut recents = desk.load().expect("load");
        let card = recents.open(leaf, &now_text(now));
        desk.save(&recents).expect("save");
        card
    }

    fn close(&self, card: Uuid) {
        let desk = self.desk.lock().expect("desk");
        let mut recents = desk.load().expect("load");
        recents.close(card);
        desk.save(&recents).expect("save");
    }

    fn recents(&self) -> Recents {
        self.desk.lock().expect("desk").load().expect("load")
    }

    fn save_place(&self, card: Uuid, leaf: Uuid, place: Option<&ReadingPlace>) {
        self.desk
            .lock()
            .expect("desk")
            .save_place(card, leaf, place)
            .expect("place");
    }

    fn leaves(&self) -> Vec<Uuid> {
        self.recents().groups()[0]
            .cards
            .iter()
            .map(|card| card.leaf_id)
            .collect()
    }

    fn exchange(&mut self, folder: &Folder, now: i64) -> MirrorOutcome {
        let here = Here {
            device: self.name,
            is_reference: self.is_reference,
            now,
        };
        let files = Watching {
            folder,
            desk: &self.desk,
        };
        let outcome = mirror(&files, &self.desk, &self.preferences, here).expect("mirror");
        self.preferences.extend(outcome.preferences.clone());
        for name in &outcome.forgotten_preferences {
            self.preferences.remove(name);
        }
        outcome
    }
}

#[test]
fn the_mac_takes_the_phones_desk_and_sets_its_own_aside() {
    let folder = Folder::default();
    let (mut phone, mut mac) = (Device::new("phone", true), Device::new("mac", false));
    let (on_phone, on_mac) = (Uuid::new_v4(), Uuid::new_v4());
    phone.open(on_phone, 1_000);
    mac.open(on_mac, 2_000);
    phone.preferences.insert("sort".into(), "title".into());
    mac.preferences.insert("sort".into(), "date".into());
    mac.preferences.insert("accent".into(), "pink".into());

    phone.exchange(&folder, 3_000);
    let outcome = mac.exchange(&folder, 4_000);

    assert!(outcome.desk_changed);
    assert_eq!(mac.leaves(), vec![on_phone]);
    assert_eq!(mac.preferences["sort"], "title");
    // The phone never chose an accent: the Mac goes back to the default.
    assert!(!mac.preferences.contains_key("accent"));
    assert!(folder.0.borrow()["mac.set-aside"].contains(&on_mac.to_string()));
}

#[test]
fn a_card_closed_or_opened_on_one_device_follows_to_the_other() {
    let folder = Folder::default();
    let (mut phone, mut mac) = (Device::new("phone", true), Device::new("mac", false));
    let (first, second) = (Uuid::new_v4(), Uuid::new_v4());
    let card = phone.open(first, 1_000);
    phone.exchange(&folder, 2_000);
    mac.exchange(&folder, 3_000);

    mac.open(second, 4_000);
    mac.exchange(&folder, 4_000);
    phone.exchange(&folder, 5_000);
    assert!(phone.leaves().contains(&second));

    phone.close(card);
    phone.exchange(&folder, 6_000);
    mac.exchange(&folder, 7_000);
    assert_eq!(mac.leaves(), vec![second]);
}

#[test]
fn the_place_in_a_leaf_follows_and_so_does_going_back_to_the_top() {
    let folder = Folder::default();
    let (mut phone, mut mac) = (Device::new("phone", true), Device::new("mac", false));
    let leaf = Uuid::new_v4();
    let card = phone.open(leaf, 1_000);
    phone.exchange(&folder, 2_000);
    mac.exchange(&folder, 3_000);

    let place = ReadingPlace {
        block: None,
        shift: 120.0,
    };
    mac.save_place(card, leaf, Some(&place));
    mac.exchange(&folder, 4_000);
    phone.exchange(&folder, 5_000);
    assert_eq!(
        phone.recents().card(card).and_then(RecentCard::place),
        Some(&place)
    );

    phone.save_place(card, leaf, None);
    phone.exchange(&folder, 6_000);
    mac.exchange(&folder, 7_000);
    assert_eq!(mac.recents().card(card).and_then(RecentCard::place), None);
}

#[test]
fn nothing_is_written_when_nothing_changed() {
    let folder = Folder::default();
    let mut phone = Device::new("phone", true);
    phone.open(Uuid::new_v4(), 1_000);
    phone.exchange(&folder, 2_000);
    let written = folder.0.borrow()["phone"].clone();

    let outcome = phone.exchange(&folder, 9_000);

    assert_eq!(outcome, MirrorOutcome::default());
    assert_eq!(folder.0.borrow()["phone"], written);
}
