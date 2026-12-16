//! The publishing flow over real HTTP (`reqwest`) against a local mock of
//! the API and its bucket (`ATTEST_MODE=off`, PUBLISH-API.md).

#[path = "support/publish_fakes.rs"]
mod fakes;
#[path = "support/publish_mock.rs"]
mod mock;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use fakes::{EchoAttest, MemoryKeychain};
use pinkha::application::publish::{
    PageAsset, PageSource, PublishClient, PublishError, RenderedPage, RetryPolicy,
};
use pinkha::infrastructure::publish_http::ReqwestTransport;
use publish_api::{AssetKind, ErrorCode};
use uuid::Uuid;

struct Page {
    text: &'static str,
    images: Vec<&'static [u8]>,
}

impl PageSource for Page {
    fn render(
        &self,
        _leaf_id: Uuid,
        page_id: &str,
        _linked: &HashMap<Uuid, String>,
    ) -> Result<RenderedPage, PublishError> {
        let mut page = RenderedPage::new(Vec::new());
        let mut html = format!("<!doctype html><p>{}</p>", self.text);
        for image in &self.images {
            let name = page.add_asset(PageAsset::new(image.to_vec(), AssetKind::Png));
            html.push_str(&format!("<img src=\"/{page_id}/{name}\" alt=\"\">"));
        }
        page.html = html.into_bytes();
        Ok(page)
    }
}

struct Rig {
    mock: mock::Mock,
    attest: Arc<EchoAttest>,
    keychain: Arc<MemoryKeychain>,
    client: PublishClient<ReqwestTransport>,
}

async fn rig() -> Rig {
    let mock = mock::start().await;
    let attest = Arc::new(EchoAttest::default());
    let keychain = Arc::new(MemoryKeychain::default());
    let client = PublishClient::new(
        &mock.base,
        ReqwestTransport::new().expect("client"),
        attest.clone(),
        keychain.clone(),
    )
    .with_retry(RetryPolicy {
        attempts: 3,
        first_delay: Duration::from_millis(10),
    });
    Rig {
        mock,
        attest,
        keychain,
        client,
    }
}

#[tokio::test]
async fn publish_update_unpublish() {
    let rig = rig().await;
    let leaf = Uuid::new_v4();

    let first = rig
        .client
        .publish(
            leaf,
            &Page {
                text: "v1",
                images: vec![b"cat", b"dog"],
            },
        )
        .await
        .expect("publishes");
    assert!(first.first_publish);
    assert_eq!((first.uploaded_images, first.skipped_images), (2, 0));
    let log = rig.mock.log();
    let uploads: Vec<&String> = log.iter().filter(|line| line.starts_with("S3")).collect();
    assert_eq!(uploads.len(), 3);
    assert_eq!(
        uploads[2],
        &format!("S3 PUT {}", first.page_id),
        "HTML last: {log:?}"
    );
    let served = rig.mock.with(|state| {
        state.pages[&first.page_id]
            .objects
            .get(&first.page_id)
            .cloned()
    });
    assert!(
        String::from_utf8(served.expect("html stored"))
            .expect("utf-8")
            .contains("v1")
    );

    let before = rig.mock.log().len();
    let update = rig
        .client
        .publish(
            leaf,
            &Page {
                text: "v2",
                images: vec![b"cat", b"bird"],
            },
        )
        .await
        .expect("updates");
    assert_eq!(update.page_id, first.page_id);
    assert_eq!((update.uploaded_images, update.skipped_images), (1, 1));
    assert!(update.uploaded_html);
    let log = rig.mock.log()[before..].to_vec();
    assert_eq!(log.len(), 3, "PUT, the new image, the HTML: {log:?}");
    // The dropped image is gone, the kept one was never sent again.
    let objects = rig
        .mock
        .with(|state| state.pages[&first.page_id].objects.len());
    assert_eq!(objects, 3);

    rig.client
        .unpublish(leaf, false)
        .await
        .expect("unpublishes");
    assert!(rig.mock.with(|state| state.pages.is_empty()));
    assert!(rig.keychain.items.lock().expect("items").is_empty());
    // Only the key's registration and three signed calls carried a signer.
    assert_eq!(rig.mock.with(|state| state.signers.len()), 3);
}

#[tokio::test]
async fn a_rotated_key_is_registered_again_and_the_update_goes_through() {
    let rig = rig().await;
    let leaf = Uuid::new_v4();
    rig.client
        .publish(
            leaf,
            &Page {
                text: "a",
                images: vec![],
            },
        )
        .await
        .expect("publishes");
    assert_eq!(
        rig.keychain.key().as_deref(),
        Some(EchoAttest::key_id(1).as_str())
    );

    // The server forgot every key (a wiped table).
    rig.mock.with(|state| state.keys.clear());
    rig.client
        .publish(
            leaf,
            &Page {
                text: "b",
                images: vec![],
            },
        )
        .await
        .expect("re-attests then updates");
    assert_eq!(
        rig.keychain.key().as_deref(),
        Some(EchoAttest::key_id(2).as_str())
    );

    // The device lost its key (restored from a backup).
    rig.attest
        .lost
        .lock()
        .expect("lost")
        .insert(EchoAttest::key_id(2));
    rig.client
        .publish(
            leaf,
            &Page {
                text: "c",
                images: vec![],
            },
        )
        .await
        .expect("re-attests then updates");
    assert_eq!(
        rig.keychain.key().as_deref(),
        Some(EchoAttest::key_id(3).as_str())
    );
    let signers = rig.mock.with(|state| state.signers.clone());
    assert_eq!(
        signers.last().map(String::as_str),
        Some(EchoAttest::key_id(3).as_str())
    );
}

#[tokio::test]
async fn gateway_throttling_is_absorbed_and_typed_errors_come_back() {
    let rig = rig().await;
    rig.mock.with(|state| state.throttle = 2);
    let leaf = Uuid::new_v4();
    rig.client
        .publish(
            leaf,
            &Page {
                text: "a",
                images: vec![],
            },
        )
        .await
        .expect("publishes after the throttle");

    rig.mock.with(|state| {
        for page in state.pages.values_mut() {
            page.token = "pkp_wrong".into();
        }
    });
    let error = rig
        .client
        .publish(
            leaf,
            &Page {
                text: "b",
                images: vec![],
            },
        )
        .await;
    assert!(matches!(
        error,
        Err(PublishError::Rejected {
            code: ErrorCode::TokenInvalid,
            ..
        })
    ));

    rig.mock.with(|state| state.throttle = 100);
    let error = rig.client.unpublish(leaf, false).await;
    assert_eq!(error, Err(PublishError::Throttled));
}

#[tokio::test]
async fn no_server_is_a_network_error() {
    let client = PublishClient::new(
        "http://127.0.0.1:9",
        ReqwestTransport::new().expect("client"),
        Arc::new(EchoAttest::default()),
        Arc::new(MemoryKeychain::default()),
    )
    .with_retry(RetryPolicy {
        attempts: 2,
        first_delay: Duration::from_millis(1),
    });
    let error = client
        .publish(
            Uuid::new_v4(),
            &Page {
                text: "a",
                images: vec![],
            },
        )
        .await;
    assert!(matches!(error, Err(PublishError::Network(_))));
}
