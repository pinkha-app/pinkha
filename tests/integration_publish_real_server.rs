//! The publishing flow against Pinkha Manager's real `server/api`, run
//! locally in `ATTEST_MODE=off`. Ignored by default: it needs that server
//! running, which CI does not start.
//!
//! ```sh
//! (cd server/api && ATTEST_MODE=off cargo run)      # serves :8787
//! cargo test --test integration_publish_real_server -- --ignored
//! ```
//!
//! `PINKHA_API_URL` overrides the address. The local server signs upload
//! URLs for `https://objects.invalid/<key>`, which nothing answers: the
//! transport below catches those uploads (checking they carry the signed
//! headers) and forwards every API call to the real server.

#[path = "support/publish_fakes.rs"]
mod fakes;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use fakes::{EchoAttest, MemoryKeychain};
use pinkha::application::publish::{
    HttpRequest, HttpResponse, PageAsset, PageSource, PublishClient, PublishError, RenderedPage,
    Transport,
};
use pinkha::infrastructure::publish_http::ReqwestTransport;
use publish_api::AssetKind;
use uuid::Uuid;

const FAKE_BUCKET: &str = "https://objects.invalid/";

/// Real HTTP for the API, a catcher for the unreachable bucket.
struct CatchingTransport {
    real: ReqwestTransport,
    caught: Mutex<Vec<String>>,
}

impl Transport for CatchingTransport {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, String> {
        let Some(key) = request.url.strip_prefix(FAKE_BUCKET) else {
            return self.real.send(request).await;
        };
        let has = |name: &str| {
            request
                .headers
                .iter()
                .any(|(header, _)| header.eq_ignore_ascii_case(name))
        };
        if !has("content-type") || !has("x-amz-checksum-sha256") {
            return Ok(HttpResponse {
                status: 403,
                body: Vec::new(),
            });
        }
        let key = key.split('?').next().unwrap_or(key).to_string();
        self.caught.lock().map_err(|e| e.to_string())?.push(key);
        Ok(HttpResponse {
            status: 200,
            body: Vec::new(),
        })
    }
}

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
        let mut html = format!(
            "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><p>{}</p>",
            self.text
        );
        for image in &self.images {
            let name = page.add_asset(PageAsset::new(image.to_vec(), AssetKind::Jpeg));
            html.push_str(&format!("<img src=\"/{page_id}/{name}\" alt=\"\">"));
        }
        page.html = html.into_bytes();
        Ok(page)
    }
}

#[tokio::test]
#[ignore = "needs `cd server/api && ATTEST_MODE=off cargo run`"]
async fn publish_update_unpublish_against_the_real_server() {
    let base =
        std::env::var("PINKHA_API_URL").unwrap_or_else(|_| "http://127.0.0.1:8787".to_string());
    let transport = CatchingTransport {
        real: ReqwestTransport::new().expect("client"),
        caught: Mutex::new(Vec::new()),
    };
    let keychain = Arc::new(MemoryKeychain::default());
    let client = PublishClient::new(
        &base,
        transport,
        Arc::new(EchoAttest::default()),
        keychain.clone(),
    );
    let leaf = Uuid::new_v4();

    let first = client
        .publish(
            leaf,
            &Page {
                text: "v1",
                images: vec![b"one", b"two"],
            },
        )
        .await
        .expect("publishes");
    assert!(first.first_publish);
    assert_eq!((first.uploaded_images, first.uploaded_html), (2, true));

    let unchanged = client
        .publish(
            leaf,
            &Page {
                text: "v1",
                images: vec![b"one", b"two"],
            },
        )
        .await
        .expect("updates");
    assert_eq!(
        (unchanged.uploaded_images, unchanged.uploaded_html),
        (0, false),
        "an unchanged manifest gets `uploads: []`"
    );

    let update = client
        .publish(
            leaf,
            &Page {
                text: "v2",
                images: vec![b"one", b"three"],
            },
        )
        .await
        .expect("updates");
    assert_eq!((update.uploaded_images, update.skipped_images), (1, 1));
    assert!(update.uploaded_html);

    client.unpublish(leaf, false).await.expect("unpublishes");
    assert!(keychain.items.lock().expect("items").is_empty());
    assert!(keychain.key().is_some());
}
