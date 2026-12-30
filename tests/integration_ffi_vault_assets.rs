//! Covers, pictures, PDFs and videos follow a vault to another device
//! (#659). Two `PinkhaApi`s opened on one host play two devices sharing a
//! vault folder; each has its own folders of covers and pictures, as an
//! iPhone and a Mac do.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pinkha::ffi::LocalVaultFiles;
use pinkha::infrastructure::vault::store::{Download, MemoryFileSystem, VaultFileSystem};
use pinkha::{AssetFetchFfi, AssetShareFfi, PinkhaApi, asset_device_name};
use uuid::Uuid;

/// One device: its library on the shared vault, and its own folders.
struct Device {
    api: PinkhaApi,
    root: PathBuf,
}

impl Device {
    fn open(host: &Arc<LocalVaultFiles<MemoryFileSystem>>) -> Self {
        let root = std::env::temp_dir().join(format!("pinkha-assets-{}", Uuid::new_v4()));
        std::fs::create_dir_all(root.join("Covers")).expect("covers");
        std::fs::create_dir_all(root.join("Images")).expect("images");
        let api = PinkhaApi::open_vault(
            host.clone(),
            ":memory:".to_string(),
            root.join("cache").to_string_lossy().into_owned(),
        )
        .expect("open_vault");
        Self { api, root }
    }

    fn covers(&self) -> PathBuf {
        self.root.join("Covers")
    }

    fn images(&self) -> PathBuf {
        self.root.join("Images")
    }

    /// Writes a file in one of the device's folders, as the app's
    /// `ImageStorage` / `CoverImageStorage` do.
    fn keep(&self, folder: &Path, name: &str, bytes: &[u8]) -> String {
        let path = folder.join(name);
        std::fs::write(&path, bytes).expect("device file");
        path.to_string_lossy().into_owned()
    }

    fn catch_up(&self) -> pinkha::AssetCatchUpFfi {
        self.api
            .catch_up_assets(
                self.covers().to_string_lossy().into_owned(),
                self.images().to_string_lossy().into_owned(),
            )
            .expect("catch up")
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn shared_vault() -> Arc<LocalVaultFiles<MemoryFileSystem>> {
    Arc::new(LocalVaultFiles::new(MemoryFileSystem::new()))
}

/// The test's « reasonable size »: 100 bytes.
const LIMIT: u64 = 100;

fn picture_block(file: &str) -> String {
    format!(r#"{{"Image":{{"file":"{file}"}}}}"#)
}

fn vault_bytes(host: &LocalVaultFiles<MemoryFileSystem>, path: &str) -> Option<Vec<u8>> {
    host.inner().read_bytes(path).ok()
}

#[test]
fn a_picture_shared_on_one_device_is_fetched_on_the_other() {
    let host = shared_vault();
    let phone = Device::open(&host);
    let leaf = phone.api.create_leaf("Garden".into()).expect("leaf");
    let source = phone.keep(&phone.images(), "rose.png", b"png bytes of a rose");
    phone
        .api
        .add_block(leaf.clone(), picture_block("rose.png"))
        .expect("picture block");

    assert_eq!(
        phone
            .api
            .share_asset("rose.png".into(), source.clone())
            .expect("share"),
        AssetShareFfi::Written
    );
    assert_eq!(
        phone
            .api
            .share_asset("rose.png".into(), source)
            .expect("again"),
        AssetShareFfi::AlreadyThere
    );
    assert_eq!(
        vault_bytes(&host, "_assets/rose.png").as_deref(),
        Some(&b"png bytes of a rose"[..])
    );

    let mac = Device::open(&host);
    let destination = mac.images().join("rose.png");
    let fetch = |dest: &Path| {
        mac.api
            .fetch_asset("rose.png".into(), dest.to_string_lossy().into_owned())
            .expect("fetch")
    };
    assert_eq!(fetch(&destination), AssetFetchFfi::Fetched);
    assert_eq!(
        std::fs::read(&destination).expect("on the mac"),
        b"png bytes of a rose"
    );
    // A second fetch, the file already there: nothing to do, nothing lost.
    assert_eq!(fetch(&destination), AssetFetchFfi::Fetched);
    assert_eq!(
        mac.api
            .fetch_asset(
                "never-shared.png".into(),
                mac.images()
                    .join("never-shared.png")
                    .to_string_lossy()
                    .into_owned()
            )
            .expect("fetch"),
        AssetFetchFfi::Missing
    );
    assert!(!mac.images().join("never-shared.png").exists());
}

#[test]
fn a_shared_name_held_by_another_file_is_never_replaced() {
    let host = shared_vault();
    let phone = Device::open(&host);
    host.inner()
        .write_atomic("_assets/rose.png", "the vault's rose")
        .expect("seed");
    let source = phone.keep(&phone.images(), "rose.png", b"another rose, longer");
    assert_eq!(
        phone
            .api
            .share_asset("rose.png".into(), source)
            .expect("share"),
        AssetShareFfi::Different
    );
    assert_eq!(
        vault_bytes(&host, "_assets/rose.png").as_deref(),
        Some(&b"the vault's rose"[..])
    );
}

#[test]
fn the_catch_up_copies_what_the_library_names_and_nothing_else() {
    let host = shared_vault();
    let phone = Device::open(&host);
    let leaf = phone.api.create_leaf("Trip".into()).expect("leaf");
    // Written by an earlier build, or by an import: never shared.
    phone.keep(&phone.images(), "late.png", b"late picture");
    phone.keep(&phone.covers(), "sky.jpg", b"cover of the trip");
    phone.keep(&phone.images(), "orphan.png", b"named by nothing");
    phone
        .api
        .add_block(leaf.clone(), picture_block("late.png"))
        .expect("picture");
    phone
        .api
        .add_block(leaf.clone(), picture_block("gone.png"))
        .expect("a picture this device lost");
    phone
        .api
        .update_leaf_cover(leaf.clone(), Some("sky.jpg".into()))
        .expect("cover");

    let first = phone.catch_up();
    assert_eq!(
        (
            first.copied,
            first.already_there,
            first.different,
            first.missing_here
        ),
        (2, 0, 0, 1)
    );
    assert!(vault_bytes(&host, "_assets/late.png").is_some());
    assert!(vault_bytes(&host, "_assets/sky.jpg").is_some());
    assert!(
        vault_bytes(&host, "_assets/orphan.png").is_none(),
        "a file no leaf names stays out of the vault"
    );

    // At the next opening, nothing left to do.
    let again = phone.catch_up();
    assert_eq!((again.copied, again.already_there), (0, 2));

    // Another device catches up too: what it lacks is not an error.
    let mac = Device::open(&host);
    let on_mac = mac.catch_up();
    assert_eq!(
        (on_mac.copied, on_mac.already_there, on_mac.missing_here),
        (0, 2, 1)
    );
}

#[test]
fn a_picture_still_in_icloud_is_on_its_way() {
    let host = shared_vault();
    let mac = Device::open(&host);
    host.inner()
        .write_atomic("_assets/far.png", "downloading")
        .expect("seed");
    host.inner()
        .set_download("_assets/far.png", Download::NotDownloaded);
    let destination = mac.images().join("far.png");
    let fetch = || {
        mac.api
            .fetch_asset("far.png".into(), destination.to_string_lossy().into_owned())
            .expect("fetch")
    };

    assert_eq!(fetch(), AssetFetchFfi::OnItsWay);
    assert!(!destination.exists(), "nothing half-written on the device");
    assert!(
        host.inner()
            .requested_downloads()
            .contains(&"_assets/far.png".to_string()),
        "iCloud was asked for it"
    );

    host.inner()
        .set_download("_assets/far.png", Download::Local);
    assert_eq!(fetch(), AssetFetchFfi::Fetched);
    assert_eq!(
        std::fs::read(&destination).expect("arrived"),
        b"downloading"
    );
}

#[test]
fn a_picture_named_by_a_path_of_the_vault_is_fetched_and_never_leaves_it() {
    let host = shared_vault();
    let mac = Device::open(&host);
    host.inner()
        .write_atomic("Trips/photo.png", "from obsidian")
        .expect("seed");
    let name = asset_device_name("Trips/photo.png".into());
    assert_ne!(name, asset_device_name("Garden/photo.png".into()));
    let destination = mac.images().join(&name);
    assert_eq!(
        mac.api
            .fetch_asset(
                "Trips/photo.png".into(),
                destination.to_string_lossy().into_owned()
            )
            .expect("fetch"),
        AssetFetchFfi::Fetched
    );
    assert_eq!(
        std::fs::read(&destination).expect("fetched"),
        b"from obsidian"
    );

    for escape in [
        "../secret.png",
        "/etc/hosts",
        "Trips/../../secret.png",
        "a\\b.png",
    ] {
        let target = mac.images().join("escape");
        assert_eq!(
            mac.api
                .fetch_asset(escape.into(), target.to_string_lossy().into_owned())
                .expect("refused calmly"),
            AssetFetchFfi::Missing,
            "{escape}"
        );
        assert!(!target.exists());
    }
}

#[test]
fn a_classic_library_has_nothing_to_keep_in_step() {
    let dir = std::env::temp_dir().join(format!("pinkha-classic-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("dir");
    let api = PinkhaApi::new(dir.join("pinkha.db").to_string_lossy().into_owned()).expect("api");
    let file = dir.join("a.png");
    std::fs::write(&file, b"png").expect("file");
    let path = file.to_string_lossy().into_owned();

    assert_eq!(
        api.share_asset("a.png".into(), path.clone())
            .expect("share"),
        AssetShareFfi::NotAVault
    );
    assert_eq!(
        api.fetch_asset("a.png".into(), path).expect("fetch"),
        AssetFetchFfi::NotAVault
    );
    let report = api
        .catch_up_assets(
            dir.to_string_lossy().into_owned(),
            dir.to_string_lossy().into_owned(),
        )
        .expect("catch up");
    assert_eq!(report, pinkha::AssetCatchUpFfi::default());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_other_device_brings_its_pictures_in_one_pass_and_leaves_heavy_files_to_their_row() {
    let host = shared_vault();
    let phone = Device::open(&host);
    let leaf = phone.api.create_leaf("Trip".into()).expect("leaf");
    for block in ["rose.png", "Trips/photo.png", "far.png", "lost.png"] {
        phone
            .api
            .add_block(leaf.clone(), picture_block(block))
            .expect("picture");
    }
    phone
        .api
        .update_leaf_cover(leaf.clone(), Some("sky.jpg".into()))
        .expect("cover");
    let files = host.inner();
    files
        .write_atomic("_assets/rose.png", "rose")
        .expect("seed");
    files.write_atomic("_assets/sky.jpg", "sky").expect("seed");
    files
        .write_atomic("Trips/photo.png", "from obsidian")
        .expect("seed");
    files.write_atomic("_assets/far.png", "far").expect("seed");
    files.set_download("_assets/far.png", Download::NotDownloaded);
    // A video, and a PDF over the limit: never downloaded unseen.
    phone
        .api
        .add_block(leaf.clone(), r#"{"Video":{"file":"trip.mov"}}"#.into())
        .expect("video");
    phone
        .api
        .add_block(leaf.clone(), r#"{"Pdf":{"file":"atlas.pdf"}}"#.into())
        .expect("pdf");
    files
        .write_atomic("_assets/trip.mov", "a video")
        .expect("seed");
    files
        .write_atomic("_assets/atlas.pdf", &"page ".repeat(40))
        .expect("seed");

    let mac = Device::open(&host);
    let bring = || {
        mac.api
            .fetch_missing_assets(
                mac.covers().to_string_lossy().into_owned(),
                mac.images().to_string_lossy().into_owned(),
                LIMIT,
            )
            .expect("fetch missing")
    };
    let first = bring();
    assert_eq!(
        (
            first.fetched,
            first.on_their_way,
            first.missing,
            first.deferred
        ),
        (3, 1, 1, 2),
        "rose, sky and the vault path arrive; far is downloading; lost is nowhere; \
         the video and the big PDF wait for their row"
    );
    assert!(!mac.images().join("trip.mov").exists());
    assert!(!mac.images().join("atlas.pdf").exists());
    // Its row shown, the video is fetched on its own.
    let video = mac.images().join("trip.mov");
    assert_eq!(
        mac.api
            .fetch_asset("trip.mov".into(), video.to_string_lossy().into_owned())
            .expect("fetch video"),
        AssetFetchFfi::Fetched
    );
    assert_eq!(
        std::fs::read(mac.images().join("rose.png")).expect("rose"),
        b"rose"
    );
    assert_eq!(
        std::fs::read(mac.covers().join("sky.jpg")).expect("sky"),
        b"sky"
    );
    let device_name = asset_device_name("Trips/photo.png".into());
    assert_eq!(
        std::fs::read(mac.images().join(device_name)).expect("photo"),
        b"from obsidian"
    );

    files.set_download("_assets/far.png", Download::Local);
    let second = bring();
    assert_eq!(
        (second.fetched, second.on_their_way, second.missing),
        (1, 0, 1),
        "only what was still missing is looked for"
    );
}
