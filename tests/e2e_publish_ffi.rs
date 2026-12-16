//! Publishing through the FFI the app calls: a real leaf with an image,
//! rendered in Rust, sent to the local mock, updated, then unpublished.

#[path = "support/publish_fakes.rs"]
mod fakes;
#[path = "support/publish_mock.rs"]
mod mock;

use std::sync::Arc;

use fakes::{EchoAttest, MemoryKeychain};
use pinkha::{PinkhaApi, PublishError, PublishErrorCode, Publisher};
use serde_json::json;

struct Rig {
    mock: mock::Mock,
    keychain: Arc<MemoryKeychain>,
    publisher: Publisher,
    api: Arc<PinkhaApi>,
    images: std::path::PathBuf,
}

fn rig() -> Rig {
    let mock = mock::start_on_own_thread();
    let keychain = Arc::new(MemoryKeychain::default());
    let publisher = Publisher::new(
        mock.base.clone(),
        Arc::new(EchoAttest::default()),
        keychain.clone(),
    )
    .expect("publisher");
    let images = std::env::temp_dir().join(format!("pinkha-publish-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&images).expect("images dir");
    Rig {
        mock,
        keychain,
        publisher,
        api: Arc::new(PinkhaApi::new(":memory:".into()).expect("api")),
        images,
    }
}

impl Rig {
    fn images_dir(&self) -> String {
        self.images.to_string_lossy().into_owned()
    }

    fn html(&self, page_id: &str) -> String {
        let bytes = self.mock.with(|state| {
            state
                .pages
                .get(page_id)
                .and_then(|page| page.objects.get(page_id))
                .cloned()
        });
        String::from_utf8(bytes.unwrap_or_default()).unwrap_or_default()
    }
}

#[test]
fn a_leaf_is_published_updated_and_unpublished() {
    let rig = rig();
    std::fs::write(rig.images.join("photo.jpg"), b"jpeg bytes").expect("image");
    let leaf = rig.api.create_leaf("Garden notes".into()).expect("leaf");
    rig.api
        .add_block(
            leaf.clone(),
            json!({"Text": [{"content": "Tomatoes <early>", "styles": []}]}).to_string(),
        )
        .expect("text");
    rig.api
        .add_block(
            leaf.clone(),
            json!({"Image": {"file": "photo.jpg", "caption": [], "width": "Full"}}).to_string(),
        )
        .expect("image");

    assert_eq!(rig.publisher.publication_for_leaf(leaf.clone()), Ok(None));
    let first = rig
        .publisher
        .publish(rig.api.clone(), leaf.clone(), rig.images_dir())
        .expect("publishes");
    assert!(first.first_publish);
    assert_eq!(first.uploaded_images, 1);
    let html = rig.html(&first.page_id);
    assert!(html.contains("Garden notes"));
    assert!(html.contains("Tomatoes &lt;early&gt;"));
    assert!(html.contains(&format!("src=\"/{}/", first.page_id)));

    let listed = rig.publisher.publications().expect("lists");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].leaf_id, leaf);
    assert_eq!(listed[0].url, first.url);
    // The token is in the Keychain, never in what the UI reads.
    assert!(
        rig.keychain.items.lock().expect("items")[0]
            .token
            .starts_with("pkp_")
    );

    rig.api
        .add_block(
            leaf.clone(),
            json!({"Text": [{"content": "Basil", "styles": []}]}).to_string(),
        )
        .expect("more text");
    let update = rig
        .publisher
        .publish(rig.api.clone(), leaf.clone(), rig.images_dir())
        .expect("updates");
    assert_eq!(update.page_id, first.page_id);
    assert_eq!((update.uploaded_images, update.skipped_images), (0, 1));
    assert!(update.uploaded_html);
    assert!(rig.html(&first.page_id).contains("Basil"));

    rig.publisher.unpublish(leaf.clone()).expect("unpublishes");
    assert_eq!(rig.publisher.publication_for_leaf(leaf.clone()), Ok(None));
    assert!(rig.mock.with(|state| state.pages.is_empty()));
    assert_eq!(
        rig.publisher.unpublish(leaf),
        Err(PublishError::NotPublished)
    );
}

#[test]
fn a_lost_token_is_reported_then_forgotten_for_a_new_link() {
    let rig = rig();
    let leaf = rig.api.create_leaf("Note".into()).expect("leaf");
    let first = rig
        .publisher
        .publish(rig.api.clone(), leaf.clone(), rig.images_dir())
        .expect("publishes");
    rig.mock.with(|state| {
        for page in state.pages.values_mut() {
            page.token = "pkp_other".into();
        }
    });
    let error = rig
        .publisher
        .publish(rig.api.clone(), leaf.clone(), rig.images_dir());
    assert!(matches!(
        error,
        Err(PublishError::Rejected {
            code: PublishErrorCode::TokenInvalid,
            ..
        })
    ));
    rig.publisher
        .forget_publication(leaf.clone())
        .expect("forgets");
    let fresh = rig
        .publisher
        .publish(rig.api.clone(), leaf, rig.images_dir())
        .expect("republishes");
    assert!(fresh.first_publish);
    assert_ne!(fresh.page_id, first.page_id);
}

#[test]
fn the_simulator_and_an_unconfigured_build_say_so() {
    let rig = rig();
    let leaf = rig.api.create_leaf("Note".into()).expect("leaf");

    let simulator = Publisher::new(
        rig.mock.base.clone(),
        Arc::new(EchoAttest::unsupported()),
        Arc::new(MemoryKeychain::default()),
    )
    .expect("publisher");
    assert_eq!(
        simulator
            .publish(rig.api.clone(), leaf.clone(), rig.images_dir())
            .map(|_| ()),
        Err(PublishError::AttestUnavailable)
    );

    let unconfigured = Publisher::new(
        String::new(),
        Arc::new(EchoAttest::default()),
        Arc::new(MemoryKeychain::default()),
    )
    .expect("publisher");
    assert!(!unconfigured.is_configured());
    assert!(rig.publisher.is_configured());
    assert_eq!(
        unconfigured
            .publish(rig.api.clone(), leaf.clone(), rig.images_dir())
            .map(|_| ()),
        Err(PublishError::NotConfigured)
    );
    assert_eq!(unconfigured.publications(), Ok(Vec::new()));
    assert!(rig.mock.log().is_empty());
}

#[test]
fn bad_input_is_refused_at_the_boundary() {
    let rig = rig();
    assert!(
        rig.publisher
            .publish(rig.api.clone(), "not-a-uuid".into(), rig.images_dir())
            .is_err()
    );
    assert!(rig.publisher.unpublish("x".into()).is_err());
    assert!(rig.publisher.publication_for_leaf("x".into()).is_err());
    assert!(rig.publisher.forget_publication("x".into()).is_err());
    let missing = uuid::Uuid::new_v4().to_string();
    let error = rig
        .publisher
        .publish(rig.api.clone(), missing, rig.images_dir());
    assert!(matches!(error, Err(PublishError::Render { .. })));
}
