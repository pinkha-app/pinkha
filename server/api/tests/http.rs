//! End to end over HTTP: the router, the use cases, the production App Attest
//! verifier (on a fake Apple root), in-memory storage.

mod support;

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use http_body_util::BodyExt;
use pinkha_api::application::ports::{Clock, GlobalCaps};
use pinkha_api::application::publisher::{Publisher, Quotas, Settings};
use pinkha_api::infrastructure::app_attest::{AppleAppAttest, Environment};
use pinkha_api::infrastructure::memory::{MemoryObjects, MemoryStore};
use pinkha_api::infrastructure::system::OsRandom;
use pinkha_api::interface::routes::router;
use publish_api::{ASSERTION_HEADER, ATTEST_KEY_HEADER, client_data_hash};
use serde_json::{Value, json};
use support::{APP_ID, FakeApple, FakeDevice};
use tower::ServiceExt;

struct FixedClock;
impl Clock for FixedClock {
    fn now(&self) -> i64 {
        1_797_400_000
    }
}

struct Harness {
    app: Router,
    apple: FakeApple,
    store: Arc<MemoryStore>,
    objects: Arc<MemoryObjects>,
}

struct Reply {
    status: StatusCode,
    body: Value,
}

impl Reply {
    fn error(&self) -> &str {
        self.body["error"].as_str().unwrap_or("")
    }
}

fn harness_with(settings: Settings) -> Harness {
    let apple = FakeApple::new();
    let store = Arc::new(MemoryStore::default());
    let objects = Arc::new(MemoryObjects::default());
    let publisher = Publisher {
        store: store.clone(),
        objects: objects.clone(),
        attest: Arc::new(AppleAppAttest::new(
            apple.root_der.clone(),
            APP_ID,
            Environment::Production,
        )),
        clock: Arc::new(FixedClock),
        random: Arc::new(OsRandom::new()),
        settings,
    };
    Harness {
        app: router(Arc::new(publisher)),
        apple,
        store,
        objects,
    }
}

fn harness() -> Harness {
    harness_with(Settings::new("pages.example"))
}

fn sha(fill: char) -> String {
    std::iter::repeat_n(fill, 64).collect()
}

fn manifest(html: char, images: &[(char, &str)]) -> Value {
    json!({
        "html": { "sha256": sha(html), "size": 1000 },
        "assets": images.iter().map(|(fill, ext)| json!({
            "name": format!("{}.{ext}", sha(*fill)), "sha256": sha(*fill), "size": 500
        })).collect::<Vec<_>>(),
    })
}

impl Harness {
    async fn send(&self, request: Request<Body>) -> Reply {
        let response = self.app.clone().oneshot(request).await.expect("response");
        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Reply { status, body }
    }

    async fn post_json(&self, path: &str, body: &Value) -> Reply {
        let request = Request::post(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("request");
        self.send(request).await
    }

    async fn device(&self) -> FakeDevice {
        let challenge = self.post_json("/attest/challenge", &json!({})).await;
        assert_eq!(challenge.status, StatusCode::OK);
        let challenge_b64 = challenge.body["challenge"]
            .as_str()
            .expect("challenge")
            .to_string();
        let raw = STANDARD.decode(&challenge_b64).expect("base64");
        let (device, attestation) = self.apple.attest_ok(&raw);
        let registered = self
            .post_json(
                "/attest/keys",
                &json!({
                    "key_id": STANDARD.encode(&device.key_id),
                    "attestation": STANDARD.encode(attestation),
                    "challenge": challenge_b64,
                }),
            )
            .await;
        assert_eq!(
            registered.status,
            StatusCode::NO_CONTENT,
            "{:?}",
            registered.body
        );
        device
    }

    fn signed(
        &self,
        device: &mut FakeDevice,
        method: &str,
        path: &str,
        body: &[u8],
        token: Option<&str>,
    ) -> Request<Body> {
        let assertion = device.assert(&client_data_hash(method, path, body));
        let mut builder = Request::builder()
            .method(method)
            .uri(path)
            .header(ATTEST_KEY_HEADER, STANDARD.encode(&device.key_id))
            .header(ASSERTION_HEADER, STANDARD.encode(assertion));
        if let Some(token) = token {
            builder = builder.header("authorization", format!("Bearer {token}"));
        }
        builder.body(Body::from(body.to_vec())).expect("request")
    }

    async fn create(&self, device: &mut FakeDevice) -> Reply {
        let request = self.signed(device, "POST", "/pages", b"", None);
        self.send(request).await
    }

    async fn put(&self, device: &mut FakeDevice, page: &str, token: &str, body: &Value) -> Reply {
        let path = format!("/pages/{page}");
        let request = self.signed(
            device,
            "PUT",
            &path,
            body.to_string().as_bytes(),
            Some(token),
        );
        self.send(request).await
    }

    async fn delete(&self, page: &str, token: Option<&str>) -> Reply {
        let mut builder = Request::delete(format!("/pages/{page}"));
        if let Some(token) = token {
            builder = builder.header("authorization", format!("Bearer {token}"));
        }
        self.send(builder.body(Body::empty()).expect("request"))
            .await
    }
}

fn upload_keys(reply: &Reply) -> Vec<String> {
    reply.body["uploads"]
        .as_array()
        .map(|uploads| {
            uploads
                .iter()
                .filter_map(|u| u["key"].as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn publish_update_and_unpublish_a_page() {
    let h = harness();
    let mut device = h.device().await;

    let created = h.create(&mut device).await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.body);
    let page = created.body["page_id"].as_str().expect("id").to_string();
    let token = created.body["token"].as_str().expect("token").to_string();
    assert!(publish_api::is_page_id(&page));
    assert!(publish_api::is_token(&token));
    assert_eq!(created.body["url"], format!("https://pages.example/{page}"));

    // First publication: both images, then the HTML, last.
    let first = h
        .put(
            &mut device,
            &page,
            &token,
            &manifest('0', &[('a', "jpg"), ('b', "png")]),
        )
        .await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.body);
    assert_eq!(
        upload_keys(&first),
        vec![
            format!("{page}/{}.jpg", sha('a')),
            format!("{page}/{}.png", sha('b')),
            page.clone()
        ]
    );
    assert_eq!(
        first.body["uploads"][2]["headers"]["Content-Type"],
        "text/html; charset=utf-8"
    );
    assert_eq!(h.store.totals().expect("totals"), (2000, 3));

    // Update: image b replaced by c, HTML changed. Only c and the HTML upload; b goes.
    let second = h
        .put(
            &mut device,
            &page,
            &token,
            &manifest('1', &[('a', "jpg"), ('c', "webp")]),
        )
        .await;
    assert_eq!(second.status, StatusCode::OK, "{:?}", second.body);
    assert_eq!(
        upload_keys(&second),
        vec![format!("{page}/{}.webp", sha('c')), page.clone()]
    );
    assert_eq!(
        h.objects.deleted(),
        vec![format!("{page}/{}.png", sha('b'))]
    );

    // Same manifest again: nothing to upload.
    let third = h
        .put(
            &mut device,
            &page,
            &token,
            &manifest('1', &[('a', "jpg"), ('c', "webp")]),
        )
        .await;
    assert_eq!(upload_keys(&third), Vec::<String>::new());

    // Unpublish with the token alone: every object goes, totals return to zero.
    let deleted = h.delete(&page, Some(&token)).await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let gone = h.objects.deleted();
    assert!(gone.contains(&page) && gone.contains(&format!("{page}/{}.jpg", sha('a'))));
    assert_eq!(h.store.totals().expect("totals"), (0, 0));
    assert_eq!(
        h.store
            .live_pages(&STANDARD.encode(&device.key_id))
            .expect("live"),
        0
    );

    let after = h.put(&mut device, &page, &token, &manifest('2', &[])).await;
    assert_eq!(
        (after.status, after.error()),
        (StatusCode::NOT_FOUND, "page_not_found")
    );
}

#[tokio::test]
async fn a_replayed_assertion_is_refused() {
    let h = harness();
    let mut device = h.device().await;
    let first = h.signed(&mut device, "POST", "/pages", b"", None);
    let (parts, _) = first.into_parts();
    let replay = Request::from_parts(parts.clone(), Body::empty());
    assert_eq!(
        h.send(Request::from_parts(parts, Body::empty()))
            .await
            .status,
        StatusCode::CREATED
    );
    let again = h.send(replay).await;
    assert_eq!(
        (again.status, again.error()),
        (StatusCode::UNAUTHORIZED, "attest_counter")
    );
}

#[tokio::test]
async fn an_assertion_only_signs_its_own_request() {
    let h = harness();
    let mut device = h.device().await;
    let mut request = h.signed(&mut device, "POST", "/pages", b"", None);
    *request.uri_mut() = "/pages/k3v7q2mzx4a6ndt5ry2hwe7bpu".parse().expect("uri");
    *request.method_mut() = axum::http::Method::PUT;
    let reply = h.send(request).await;
    assert_eq!(
        (reply.status, reply.error()),
        (StatusCode::UNAUTHORIZED, "attest_invalid")
    );
}

#[tokio::test]
async fn unsigned_and_unknown_keys_are_told_apart() {
    let h = harness();
    let unsigned = h
        .send(
            Request::post("/pages")
                .body(Body::empty())
                .expect("request"),
        )
        .await;
    assert_eq!(
        (unsigned.status, unsigned.error()),
        (StatusCode::UNAUTHORIZED, "attest_required")
    );

    let (mut stranger, _) = h.apple.attest_ok(b"never registered");
    let unknown = h.create(&mut stranger).await;
    assert_eq!(
        (unknown.status, unknown.error()),
        (StatusCode::UNAUTHORIZED, "attest_key_unknown")
    );
}

#[tokio::test]
async fn a_challenge_serves_once() {
    let h = harness();
    let challenge = h.post_json("/attest/challenge", &json!({})).await;
    let b64 = challenge.body["challenge"]
        .as_str()
        .expect("challenge")
        .to_string();
    let raw = STANDARD.decode(&b64).expect("base64");
    let body = |device: &FakeDevice, attestation: &[u8]| json!({ "key_id": STANDARD.encode(&device.key_id), "attestation": STANDARD.encode(attestation), "challenge": b64 });
    let (first, attestation) = h.apple.attest_ok(&raw);
    assert_eq!(
        h.post_json("/attest/keys", &body(&first, &attestation))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    let (second, attestation) = h.apple.attest_ok(&raw);
    let reply = h
        .post_json("/attest/keys", &body(&second, &attestation))
        .await;
    assert_eq!(
        (reply.status, reply.error()),
        (StatusCode::UNAUTHORIZED, "challenge_invalid")
    );
}

#[tokio::test]
async fn only_the_token_owns_the_page() {
    let h = harness();
    let mut device = h.device().await;
    let created = h.create(&mut device).await;
    let page = created.body["page_id"].as_str().expect("id").to_string();
    let forged = format!("pkp_{}", "A".repeat(43));

    let put = h
        .put(&mut device, &page, &forged, &manifest('0', &[]))
        .await;
    assert_eq!(
        (put.status, put.error()),
        (StatusCode::FORBIDDEN, "token_invalid")
    );
    let delete = h.delete(&page, Some(&forged)).await;
    assert_eq!(
        (delete.status, delete.error()),
        (StatusCode::FORBIDDEN, "token_invalid")
    );
    let anonymous = h.delete(&page, None).await;
    assert_eq!(anonymous.error(), "token_invalid");
    let nonsense = h.delete("../etc", Some(&forged)).await;
    assert_eq!(nonsense.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn bad_manifests_are_named() {
    let h = harness();
    let mut device = h.device().await;
    let created = h.create(&mut device).await;
    let page = created.body["page_id"].as_str().expect("id").to_string();
    let token = created.body["token"].as_str().expect("token").to_string();

    let svg = h
        .put(&mut device, &page, &token, &manifest('0', &[('a', "svg")]))
        .await;
    assert_eq!(
        (svg.status, svg.error()),
        (StatusCode::UNSUPPORTED_MEDIA_TYPE, "unsupported_type")
    );
    let junk = h.put(&mut device, &page, &token, &json!({"html": 1})).await;
    assert_eq!(
        (junk.status, junk.error()),
        (StatusCode::BAD_REQUEST, "payload_invalid")
    );
    let huge = json!({"html": {"sha256": sha('0'), "size": 3 * 1024 * 1024}, "assets": []});
    let too_large = h.put(&mut device, &page, &token, &huge).await;
    assert_eq!(
        (too_large.status, too_large.error()),
        (StatusCode::PAYLOAD_TOO_LARGE, "too_large")
    );
}

#[tokio::test]
async fn quotas_stop_a_key() {
    let mut settings = Settings::new("pages.example");
    settings.quotas = Quotas {
        creates_per_day: 2,
        puts_per_day: 1,
        live_pages_per_key: 5,
    };
    let h = harness_with(settings);
    let mut device = h.device().await;
    let created = h.create(&mut device).await;
    assert_eq!(h.create(&mut device).await.status, StatusCode::CREATED);
    let third = h.create(&mut device).await;
    assert_eq!(
        (third.status, third.error()),
        (StatusCode::TOO_MANY_REQUESTS, "quota_exceeded")
    );

    let page = created.body["page_id"].as_str().expect("id").to_string();
    let token = created.body["token"].as_str().expect("token").to_string();
    assert_eq!(
        h.put(&mut device, &page, &token, &manifest('0', &[]))
            .await
            .status,
        StatusCode::OK
    );
    let second_put = h.put(&mut device, &page, &token, &manifest('1', &[])).await;
    assert_eq!(second_put.error(), "quota_exceeded");
}

#[tokio::test]
async fn live_pages_per_key_are_capped() {
    let mut settings = Settings::new("pages.example");
    settings.quotas = Quotas {
        live_pages_per_key: 1,
        ..Quotas::default()
    };
    let h = harness_with(settings);
    let mut device = h.device().await;
    let first = h.create(&mut device).await;
    let full = h.create(&mut device).await;
    assert_eq!(full.error(), "quota_exceeded");
    // Unpublishing frees the slot.
    let page = first.body["page_id"].as_str().expect("id").to_string();
    let token = first.body["token"].as_str().expect("token").to_string();
    assert_eq!(
        h.delete(&page, Some(&token)).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(h.create(&mut device).await.status, StatusCode::CREATED);
}

#[tokio::test]
async fn the_global_cap_refuses_growth_but_not_shrinking() {
    let mut settings = Settings::new("pages.example");
    settings.caps = GlobalCaps {
        max_bytes: 1600,
        max_objects: 10,
    };
    let h = harness_with(settings);
    let mut device = h.device().await;
    let created = h.create(&mut device).await;
    let page = created.body["page_id"].as_str().expect("id").to_string();
    let token = created.body["token"].as_str().expect("token").to_string();

    assert_eq!(
        h.put(&mut device, &page, &token, &manifest('0', &[('a', "jpg")]))
            .await
            .status,
        StatusCode::OK
    );
    let full = h
        .put(
            &mut device,
            &page,
            &token,
            &manifest('0', &[('a', "jpg"), ('b', "jpg")]),
        )
        .await;
    assert_eq!((full.status.as_u16(), full.error()), (507, "storage_full"));
    assert_eq!(
        h.put(&mut device, &page, &token, &manifest('1', &[]))
            .await
            .status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn health_answers() {
    let h = harness();
    let reply = h
        .send(
            Request::get("/health")
                .body(Body::empty())
                .expect("request"),
        )
        .await;
    assert_eq!(
        (reply.status, reply.body["status"].as_str()),
        (StatusCode::OK, Some("ok"))
    );
}
