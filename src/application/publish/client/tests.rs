//! The flow against an in-memory stand-in for the API and S3. Clocks are
//! paused: backoffs take no time.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Mutex as StdMutex;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use publish_api::{AssetKind, Manifest, client_data_hash};

use super::*;
use crate::application::publish::page::{PageAsset, sha256_hex};

const API: &str = "https://api.test";
const S3: &str = "https://s3.test/";

// ── A stand-in server ─────────────────────────────────────────────────────

#[derive(Default)]
struct Page {
    token: String,
    /// S3 key → sha256 hex of what it holds.
    objects: HashMap<String, String>,
}

#[derive(Default)]
struct State {
    keys: HashSet<String>,
    pages: HashMap<String, Page>,
    next_page: u32,
    log: Vec<String>,
    /// The next N API calls answer API Gateway's 429.
    throttle: u32,
    /// The next N calls of any kind get no answer.
    offline: u32,
    /// The next N S3 uploads answer 503.
    s3_unavailable: u32,
    /// The next N signed calls answer `attest_counter`.
    counter_refusals: u32,
    /// The next N key registrations answer `challenge_invalid`.
    challenge_refusals: u32,
    /// The next N `PUT /pages` answer `quota_exceeded`.
    quota_refusals: u32,
    /// Replaces the `url` a `PUT /pages` answers with.
    moved_url: Option<String>,
    /// Upload keys answered by `PUT /pages`, besides the right ones.
    bogus_upload: Option<Upload>,
    in_flight_signed: u32,
    max_in_flight_signed: u32,
}

#[derive(Clone, Default)]
struct FakeServer {
    state: Arc<StdMutex<State>>,
}

fn json(status: u16, value: serde_json::Value) -> HttpResponse {
    HttpResponse {
        status,
        body: value.to_string().into_bytes(),
    }
}

fn api_error(code: &str) -> HttpResponse {
    let status = serde_json::from_value::<ErrorCode>(serde_json::json!(code))
        .map(|code| code.status())
        .unwrap_or(500);
    json(
        status,
        serde_json::json!({ "error": code, "message": "test" }),
    )
}

fn find<'a>(request: &'a HttpRequest, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

impl FakeServer {
    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        f(&mut self.state.lock().expect("state"))
    }

    fn log(&self) -> Vec<String> {
        self.with(|state| state.log.clone())
    }

    fn handle_s3(&self, request: &HttpRequest) -> HttpResponse {
        let key = request.url.trim_start_matches(S3).to_string();
        self.with(|state| {
            if state.s3_unavailable > 0 {
                state.s3_unavailable -= 1;
                return HttpResponse {
                    status: 503,
                    body: Vec::new(),
                };
            }
            let checksum = STANDARD.encode(sha256(&request.body));
            if find(request, "x-amz-checksum-sha256") != Some(checksum.as_str())
                || find(request, "content-length") != Some(&request.body.len().to_string())
            {
                return HttpResponse {
                    status: 400,
                    body: Vec::new(),
                };
            }
            let page_id = key.split('/').next().unwrap_or_default().to_string();
            let Some(page) = state.pages.get_mut(&page_id) else {
                return HttpResponse {
                    status: 403,
                    body: Vec::new(),
                };
            };
            page.objects.insert(key.clone(), sha256_hex(&request.body));
            state.log.push(format!("S3 {key}"));
            HttpResponse {
                status: 200,
                body: Vec::new(),
            }
        })
    }

    fn handle_api(&self, request: &HttpRequest) -> HttpResponse {
        let path = request.url.trim_start_matches(API).to_string();
        let method = request.method.as_str();
        self.with(|state| {
            state.log.push(format!("{method} {path}"));
            if state.throttle > 0 {
                state.throttle -= 1;
                return json(429, serde_json::json!({ "message": "Too Many Requests" }));
            }
            if let Some(assertion) = find(request, ASSERTION_HEADER) {
                let key = find(request, ATTEST_KEY_HEADER).unwrap_or_default();
                if !state.keys.contains(key) {
                    return api_error("attest_key_unknown");
                }
                // The fake attestor signs by echoing the client data hash.
                let expected = client_data_hash(method, &path, &request.body);
                if STANDARD.decode(assertion).ok().as_deref() != Some(&expected[..]) {
                    return api_error("attest_invalid");
                }
                if state.counter_refusals > 0 {
                    state.counter_refusals -= 1;
                    return api_error("attest_counter");
                }
            }
            let bearer = find(request, "Authorization")
                .and_then(|value| value.strip_prefix("Bearer "))
                .map(str::to_string);
            match (method, path.as_str()) {
                ("POST", "/attest/challenge") => json(
                    200,
                    serde_json::json!({ "challenge": STANDARD.encode([7u8; 32]), "expires_in": 300 }),
                ),
                ("POST", "/attest/keys") => {
                    if state.challenge_refusals > 0 {
                        state.challenge_refusals -= 1;
                        return api_error("challenge_invalid");
                    }
                    let Ok(body) = serde_json::from_slice::<RegisterKeyRequest>(&request.body)
                    else {
                        return api_error("payload_invalid");
                    };
                    // The fake attestation is `<key id>:<sha256(challenge)>`.
                    let expected = format!(
                        "{}:{}",
                        body.key_id,
                        sha256_hex(&STANDARD.decode(&body.challenge).unwrap_or_default())
                    );
                    if STANDARD.decode(&body.attestation).ok() != Some(expected.into_bytes()) {
                        return api_error("attestation_invalid");
                    }
                    state.keys.insert(body.key_id);
                    HttpResponse {
                        status: 204,
                        body: Vec::new(),
                    }
                }
                ("POST", "/pages") => {
                    state.next_page += 1;
                    let shift = state.next_page as usize;
                    let letters = b"abcdefghijklmnopqrstuvwxyz";
                    let page_id: String =
                        (0..26).map(|i| letters[(i + shift) % 26] as char).collect();
                    let token = format!("pkp_{}", (letters[shift % 26] as char).to_string().repeat(43));
                    state.pages.insert(
                        page_id.clone(),
                        Page {
                            token: token.clone(),
                            ..Page::default()
                        },
                    );
                    json(
                        201,
                        serde_json::json!({ "page_id": page_id, "token": token, "url": format!("https://pages.test/{page_id}") }),
                    )
                }
                (_, path) if path.starts_with("/pages/") => {
                    let page_id = path.trim_start_matches("/pages/").to_string();
                    let Some(page) = state.pages.get(&page_id) else {
                        return api_error("page_not_found");
                    };
                    if bearer.as_deref() != Some(page.token.as_str()) {
                        return api_error("token_invalid");
                    }
                    if method == "DELETE" {
                        state.pages.remove(&page_id);
                        return HttpResponse {
                            status: 204,
                            body: Vec::new(),
                        };
                    }
                    if state.quota_refusals > 0 {
                        state.quota_refusals -= 1;
                        return api_error("quota_exceeded");
                    }
                    let Ok(manifest) = serde_json::from_slice::<Manifest>(&request.body) else {
                        return api_error("payload_invalid");
                    };
                    let mut uploads = Vec::new();
                    let upload = |key: String, size: u64, sha: &str, kind: &str| {
                        let checksum = STANDARD.encode(
                            (0..32)
                                .map(|i| u8::from_str_radix(&sha[i * 2..i * 2 + 2], 16).unwrap_or(0))
                                .collect::<Vec<u8>>(),
                        );
                        Upload {
                            url: format!("{S3}{key}"),
                            key,
                            headers: BTreeMap::from([
                                ("Content-Type".into(), kind.into()),
                                ("Content-Length".into(), size.to_string()),
                                ("x-amz-checksum-sha256".into(), checksum),
                            ]),
                        }
                    };
                    for asset in &manifest.assets {
                        let key = format!("{page_id}/{}", asset.name);
                        if !page.objects.contains_key(&key) {
                            let kind = asset.kind().map(AssetKind::content_type).unwrap_or("x");
                            uploads.push(upload(key, asset.size, &asset.sha256, kind));
                        }
                    }
                    if page.objects.get(&page_id) != Some(&manifest.html.sha256) {
                        // Listed first on purpose: the client must reorder.
                        uploads.insert(
                            0,
                            upload(page_id.clone(), manifest.html.size, &manifest.html.sha256, "text/html"),
                        );
                    }
                    if let Some(bogus) = state.bogus_upload.clone() {
                        uploads.push(bogus);
                    }
                    let url = state
                        .moved_url
                        .clone()
                        .unwrap_or_else(|| format!("https://pages.test/{page_id}"));
                    json(
                        200,
                        serde_json::to_value(PutPageResponse {
                            url,
                            uploads,
                            expires_in: 900,
                        })
                        .unwrap_or_default(),
                    )
                }
                _ => json(404, serde_json::json!({ "message": "Not Found" })),
            }
        })
    }
}

impl Transport for FakeServer {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse, String> {
        let offline = self.with(|state| {
            if state.offline > 0 {
                state.offline -= 1;
                true
            } else {
                false
            }
        });
        if offline {
            return Err("offline".into());
        }
        if request.url.starts_with(S3) {
            return Ok(self.handle_s3(&request));
        }
        let signed = find(&request, ASSERTION_HEADER).is_some();
        if signed {
            self.with(|state| {
                state.in_flight_signed += 1;
                state.max_in_flight_signed = state.max_in_flight_signed.max(state.in_flight_signed);
            });
            // Let any other publish run while this call is in flight.
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let response = self.handle_api(&request);
        if signed {
            self.with(|state| state.in_flight_signed -= 1);
        }
        Ok(response)
    }
}

// ── Fakes for the platform ────────────────────────────────────────────────

#[derive(Default)]
struct FakeAttest {
    unsupported: bool,
    generated: StdMutex<u32>,
    /// Keys the platform has lost (`DCError.invalidKey`).
    lost: StdMutex<HashSet<String>>,
}

impl AppAttest for FakeAttest {
    fn is_supported(&self) -> bool {
        !self.unsupported
    }
    fn generate_key(&self) -> Result<String, AttestFailure> {
        let mut generated = self.generated.lock().expect("generated");
        *generated += 1;
        Ok(format!("key-{generated}"))
    }
    fn attest_key(&self, key_id: &str, hash: &[u8; 32]) -> Result<Vec<u8>, AttestFailure> {
        Ok(format!("{key_id}:{}", sha256_hex_raw(hash)).into_bytes())
    }
    fn generate_assertion(&self, key_id: &str, hash: &[u8; 32]) -> Result<Vec<u8>, AttestFailure> {
        if self.lost.lock().expect("lost").contains(key_id) {
            return Err(AttestFailure::InvalidKey("gone".into()));
        }
        Ok(hash.to_vec())
    }
}

fn sha256_hex_raw(hash: &[u8; 32]) -> String {
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Default)]
struct FakeKeychain {
    key: StdMutex<Option<String>>,
    pages: StdMutex<Vec<Publication>>,
}

impl PublicationStore for FakeKeychain {
    fn attest_key_id(&self) -> Result<Option<String>, String> {
        Ok(self.key.lock().map_err(|e| e.to_string())?.clone())
    }
    fn set_attest_key_id(&self, key_id: Option<&str>) -> Result<(), String> {
        *self.key.lock().map_err(|e| e.to_string())? = key_id.map(str::to_string);
        Ok(())
    }
    fn publications(&self) -> Result<Vec<Publication>, String> {
        Ok(self.pages.lock().map_err(|e| e.to_string())?.clone())
    }
    fn save_publication(&self, publication: &Publication) -> Result<(), String> {
        let mut pages = self.pages.lock().map_err(|e| e.to_string())?;
        pages.retain(|known| known.page_id != publication.page_id);
        pages.push(publication.clone());
        Ok(())
    }
    fn remove_publication(&self, page_id: &str) -> Result<(), String> {
        self.pages
            .lock()
            .map_err(|e| e.to_string())?
            .retain(|known| known.page_id != page_id);
        Ok(())
    }
}

struct Source {
    text: String,
    images: Vec<Vec<u8>>,
}

impl PageSource for Source {
    fn render(
        &self,
        _leaf_id: Uuid,
        page_id: &str,
        linked: &HashMap<Uuid, String>,
    ) -> Result<RenderedPage, PublishError> {
        let mut page = RenderedPage::new(Vec::new());
        let mut html = format!("<p>{} ({} linked)</p>", self.text, linked.len());
        for image in &self.images {
            let name = page.add_asset(PageAsset::new(image.clone(), AssetKind::Jpeg));
            html.push_str(&format!("<img src=\"/{page_id}/{name}\">"));
        }
        page.html = html.into_bytes();
        Ok(page)
    }
}

fn source(text: &str, images: &[&[u8]]) -> Source {
    Source {
        text: text.into(),
        images: images.iter().map(|image| image.to_vec()).collect(),
    }
}

struct Rig {
    server: FakeServer,
    attest: Arc<FakeAttest>,
    keychain: Arc<FakeKeychain>,
    client: PublishClient<FakeServer>,
}

fn rig() -> Rig {
    rig_with(FakeAttest::default())
}

fn rig_with(attest: FakeAttest) -> Rig {
    let server = FakeServer::default();
    let attest = Arc::new(attest);
    let keychain = Arc::new(FakeKeychain::default());
    let client = PublishClient::new(
        &format!("{API}/"),
        server.clone(),
        attest.clone(),
        keychain.clone(),
    );
    Rig {
        server,
        attest,
        keychain,
        client,
    }
}

fn leaf() -> Uuid {
    Uuid::new_v4()
}

// ── The happy path ────────────────────────────────────────────────────────

#[tokio::test(start_paused = true)]
async fn a_first_publish_registers_the_key_then_uploads_images_before_html() {
    let rig = rig();
    let id = leaf();
    let outcome = rig
        .client
        .publish(id, &source("hello", &[b"one", b"two"]))
        .await
        .expect("publishes");

    assert!(outcome.first_publish);
    assert_eq!((outcome.uploaded_images, outcome.skipped_images), (2, 0));
    assert!(outcome.uploaded_html);
    let log = rig.server.log();
    assert_eq!(
        &log[..4],
        [
            "POST /attest/challenge",
            "POST /attest/keys",
            "POST /pages",
            &format!("PUT /pages/{}", outcome.page_id)
        ]
    );
    // The server listed the HTML first; it still goes last.
    assert!(log[4].starts_with(&format!("S3 {}/", outcome.page_id)));
    assert!(log[5].starts_with(&format!("S3 {}/", outcome.page_id)));
    assert_eq!(log[6], format!("S3 {}", outcome.page_id));

    let stored = rig
        .client
        .publication_for_leaf(id)
        .expect("reads")
        .expect("kept");
    assert_eq!(stored.page_id, outcome.page_id);
    assert!(is_token(&stored.token));
    assert_eq!(rig.keychain.attest_key_id(), Ok(Some("key-1".into())));
}

#[tokio::test(start_paused = true)]
async fn an_update_reuses_the_page_and_skips_unchanged_images() {
    let rig = rig();
    let id = leaf();
    let first = rig
        .client
        .publish(id, &source("v1", &[b"one", b"two"]))
        .await
        .expect("publishes");
    let before = rig.server.log().len();

    let update = rig
        .client
        .publish(id, &source("v2", &[b"one", b"two", b"three"]))
        .await
        .expect("updates");
    assert!(!update.first_publish);
    assert_eq!(update.page_id, first.page_id);
    assert_eq!((update.uploaded_images, update.skipped_images), (1, 2));
    assert!(update.uploaded_html);
    let log = rig.server.log()[before..].to_vec();
    assert_eq!(log.len(), 3, "{log:?}");
    assert_eq!(log[0], format!("PUT /pages/{}", first.page_id));
    assert_eq!(log[2], format!("S3 {}", first.page_id));

    let unchanged = rig
        .client
        .publish(id, &source("v2", &[b"one", b"two", b"three"]))
        .await
        .expect("updates");
    assert_eq!(
        (unchanged.uploaded_images, unchanged.skipped_images),
        (0, 3)
    );
    assert!(!unchanged.uploaded_html);
    assert_eq!(rig.server.log().len(), before + 4);
    assert_eq!(
        *rig.attest.generated.lock().expect("n"),
        1,
        "one key per install"
    );
}

#[tokio::test(start_paused = true)]
async fn the_page_sees_every_published_leaf_as_a_link() {
    let rig = rig();
    rig.client
        .publish(leaf(), &source("a", &[]))
        .await
        .expect("publishes");
    let id = leaf();
    rig.client
        .publish(id, &source("b", &[]))
        .await
        .expect("publishes");
    let html_key = rig
        .client
        .publication_for_leaf(id)
        .expect("ok")
        .expect("kept");
    let page = rig
        .server
        .with(|state| state.pages.contains_key(&html_key.page_id));
    assert!(page);
}

#[tokio::test(start_paused = true)]
async fn a_moved_url_is_remembered() {
    let rig = rig();
    let id = leaf();
    rig.client
        .publish(id, &source("a", &[]))
        .await
        .expect("publishes");
    rig.server
        .with(|state| state.moved_url = Some("https://pages.pinkha.app/x".into()));
    let outcome = rig
        .client
        .publish(id, &source("a", &[]))
        .await
        .expect("updates");
    assert_eq!(outcome.url, "https://pages.pinkha.app/x");
    let stored = rig
        .client
        .publication_for_leaf(id)
        .expect("ok")
        .expect("kept");
    assert_eq!(stored.url, "https://pages.pinkha.app/x");
}

// ── Unpublish ─────────────────────────────────────────────────────────────

#[tokio::test(start_paused = true)]
async fn unpublishing_sends_the_token_only_and_forgets_the_page() {
    let rig = rig();
    let id = leaf();
    let page = rig
        .client
        .publish(id, &source("a", &[]))
        .await
        .expect("publishes");

    rig.client.unpublish(id, false).await.expect("unpublishes");
    assert_eq!(
        rig.server.log().last(),
        Some(&format!("DELETE /pages/{}", page.page_id))
    );
    assert_eq!(rig.client.publication_for_leaf(id), Ok(None));
    assert!(rig.server.with(|state| state.pages.is_empty()));
    assert_eq!(
        rig.client.unpublish(id, false).await,
        Err(PublishError::NotPublished)
    );
}

#[tokio::test(start_paused = true)]
async fn unpublishing_works_without_app_attest() {
    let rig = rig_with(FakeAttest {
        unsupported: true,
        ..FakeAttest::default()
    });
    let id = leaf();
    // Published elsewhere: the token came through the synchronized Keychain.
    rig.server.with(|state| {
        state.pages.insert(
            "abcdefghijklmnopqrstuvwxyz".into(),
            Page {
                token: format!("pkp_{}", "M".repeat(43)),
                ..Page::default()
            },
        )
    });
    rig.keychain
        .save_publication(&Publication::live(
            "abcdefghijklmnopqrstuvwxyz",
            id,
            &format!("pkp_{}", "M".repeat(43)),
            "https://pages.test/abcdefghijklmnopqrstuvwxyz",
        ))
        .expect("saves");
    rig.client.unpublish(id, false).await.expect("unpublishes");
    assert_eq!(
        rig.server.log(),
        ["DELETE /pages/abcdefghijklmnopqrstuvwxyz"]
    );
    assert_eq!(rig.client.publication_for_leaf(id), Ok(None));
}

#[tokio::test(start_paused = true)]
async fn a_page_the_server_no_longer_has_is_unpublished_here_too() {
    let rig = rig();
    let id = leaf();
    rig.client
        .publish(id, &source("a", &[]))
        .await
        .expect("publishes");
    rig.server.with(|state| state.pages.clear());
    rig.client
        .unpublish(id, false)
        .await
        .expect("already gone counts as done");
    assert_eq!(rig.client.publication_for_leaf(id), Ok(None));

    let other = leaf();
    rig.client
        .publish(other, &source("b", &[]))
        .await
        .expect("publishes");
    rig.server.with(|state| state.pages.clear());
    let error = rig.client.publish(other, &source("b", &[])).await;
    assert!(matches!(
        error,
        Err(PublishError::Rejected {
            code: ErrorCode::PageNotFound,
            ..
        })
    ));
    assert_eq!(rig.client.publication_for_leaf(other), Ok(None));
}

#[tokio::test(start_paused = true)]
async fn a_wrong_token_is_reported_and_kept_until_forgotten() {
    let rig = rig();
    let id = leaf();
    rig.client
        .publish(id, &source("a", &[]))
        .await
        .expect("publishes");
    rig.server.with(|state| {
        for page in state.pages.values_mut() {
            page.token = "pkp_other".into();
        }
    });
    let error = rig.client.publish(id, &source("a", &[])).await;
    assert!(matches!(
        error,
        Err(PublishError::Rejected {
            code: ErrorCode::TokenInvalid,
            ..
        })
    ));
    let error = rig.client.unpublish(id, false).await;
    assert!(matches!(
        error,
        Err(PublishError::Rejected {
            code: ErrorCode::TokenInvalid,
            ..
        })
    ));
    assert!(rig.client.publication_for_leaf(id).expect("ok").is_some());

    rig.client.forget(id).expect("forgets");
    rig.client.forget(id).expect("forgetting twice is fine");
    let fresh = rig
        .client
        .publish(id, &source("a", &[]))
        .await
        .expect("republishes");
    assert!(fresh.first_publish);
}

// ── App Attest ────────────────────────────────────────────────────────────

#[tokio::test(start_paused = true)]
async fn an_unknown_key_is_replaced_and_the_request_replayed_once() {
    let rig = rig();
    let id = leaf();
    rig.client
        .publish(id, &source("a", &[]))
        .await
        .expect("publishes");
    // The server lost its keys (a wiped table, a reinstall elsewhere).
    rig.server.with(|state| state.keys.clear());
    let before = rig.server.log().len();

    rig.client
        .publish(id, &source("b", &[]))
        .await
        .expect("re-attests");
    let log = rig.server.log()[before..].to_vec();
    let page = rig
        .client
        .publication_for_leaf(id)
        .expect("ok")
        .expect("kept")
        .page_id;
    assert_eq!(
        &log[..4],
        [
            format!("PUT /pages/{page}"),
            "POST /attest/challenge".into(),
            "POST /attest/keys".into(),
            format!("PUT /pages/{page}"),
        ]
    );
    assert_eq!(rig.keychain.attest_key_id(), Ok(Some("key-2".into())));
}

#[tokio::test(start_paused = true)]
async fn a_key_the_platform_lost_is_replaced() {
    let rig = rig();
    let id = leaf();
    rig.client
        .publish(id, &source("a", &[]))
        .await
        .expect("publishes");
    rig.attest.lost.lock().expect("lost").insert("key-1".into());
    rig.client
        .publish(id, &source("b", &[]))
        .await
        .expect("re-attests");
    assert_eq!(rig.keychain.attest_key_id(), Ok(Some("key-2".into())));
}

#[tokio::test(start_paused = true)]
async fn a_key_that_stays_unknown_is_an_error_not_a_loop() {
    let rig = rig();
    let id = leaf();
    rig.client
        .publish(id, &source("a", &[]))
        .await
        .expect("publishes");
    rig.attest.lost.lock().expect("lost").insert("key-1".into());
    rig.attest.lost.lock().expect("lost").insert("key-2".into());
    let error = rig.client.publish(id, &source("b", &[])).await;
    assert_eq!(error.map(|_| ()), Err(PublishError::Attest("gone".into())));
}

#[tokio::test(start_paused = true)]
async fn a_counter_refusal_is_replayed_once() {
    let rig = rig();
    let id = leaf();
    rig.client
        .publish(id, &source("a", &[]))
        .await
        .expect("publishes");
    rig.server.with(|state| state.counter_refusals = 1);
    rig.client
        .publish(id, &source("b", &[]))
        .await
        .expect("replays");

    rig.server.with(|state| state.counter_refusals = 2);
    let error = rig.client.publish(id, &source("c", &[])).await;
    assert!(matches!(
        error,
        Err(PublishError::Rejected {
            code: ErrorCode::AttestCounter,
            ..
        })
    ));
}

#[tokio::test(start_paused = true)]
async fn an_expired_challenge_starts_the_registration_over_once() {
    let rig = rig();
    rig.server.with(|state| state.challenge_refusals = 1);
    rig.client
        .publish(leaf(), &source("a", &[]))
        .await
        .expect("publishes");
    assert_eq!(rig.keychain.attest_key_id(), Ok(Some("key-2".into())));

    let rig = rig_again();
    rig.server.with(|state| state.challenge_refusals = 2);
    let error = rig.client.publish(leaf(), &source("a", &[])).await;
    assert!(matches!(
        error,
        Err(PublishError::Rejected {
            code: ErrorCode::ChallengeInvalid,
            ..
        })
    ));
    assert_eq!(rig.keychain.attest_key_id(), Ok(None));
}

fn rig_again() -> Rig {
    rig()
}

#[tokio::test(start_paused = true)]
async fn without_app_attest_nothing_is_sent() {
    let rig = rig_with(FakeAttest {
        unsupported: true,
        ..FakeAttest::default()
    });
    let error = rig.client.publish(leaf(), &source("a", &[])).await;
    assert_eq!(error.map(|_| ()), Err(PublishError::AttestUnavailable));
    assert!(rig.server.log().is_empty());
}

#[tokio::test(start_paused = true)]
async fn concurrent_publishes_never_interleave_signed_calls() {
    let rig = rig();
    let (sa, sb, sc) = (source("a", &[b"x"]), source("b", &[b"y"]), source("c", &[]));
    let (a, b, c) = tokio::join!(
        rig.client.publish(leaf(), &sa),
        rig.client.publish(leaf(), &sb),
        rig.client.publish(leaf(), &sc),
    );
    assert!(a.is_ok() && b.is_ok() && c.is_ok());
    assert_eq!(rig.server.with(|state| state.max_in_flight_signed), 1);
    assert_eq!(
        *rig.attest.generated.lock().expect("n"),
        1,
        "one key, not three"
    );
}

#[tokio::test(start_paused = true)]
async fn the_concurrency_check_would_see_an_interleaving() {
    // Two clients with their own locks: proves the probe above can fail.
    let server = FakeServer::default();
    let attest = Arc::new(FakeAttest::default());
    let keychain = Arc::new(FakeKeychain::default());
    let first = PublishClient::new(API, server.clone(), attest.clone(), keychain.clone());
    first
        .publish(leaf(), &source("warm", &[]))
        .await
        .expect("registers");
    let second = PublishClient::new(API, server.clone(), attest.clone(), keychain.clone());
    let (sa, sb) = (source("a", &[]), source("b", &[]));
    let (a, b) = tokio::join!(first.publish(leaf(), &sa), second.publish(leaf(), &sb));
    assert!(a.is_ok() && b.is_ok());
    assert_eq!(server.with(|state| state.max_in_flight_signed), 2);

    // Sharing the process lock serializes them again.
    let shared = FakeServer::default();
    let a_client = PublishClient::new(API, shared.clone(), attest.clone(), keychain.clone())
        .with_signing_lock(shared_signing_lock());
    shared.with(|state| state.keys.insert("key-1".into()));
    let b_client = PublishClient::new(API, shared.clone(), attest.clone(), keychain.clone())
        .with_signing_lock(shared_signing_lock());
    let (a, b) = tokio::join!(a_client.publish(leaf(), &sa), b_client.publish(leaf(), &sb));
    assert!(a.is_ok() && b.is_ok());
    assert_eq!(shared.with(|state| state.max_in_flight_signed), 1);
}

// ── Retries ───────────────────────────────────────────────────────────────

#[tokio::test(start_paused = true)]
async fn gateway_throttling_is_retried_with_backoff() {
    let rig = rig();
    rig.server.with(|state| state.throttle = 3);
    let started = tokio::time::Instant::now();
    rig.client
        .publish(leaf(), &source("a", &[]))
        .await
        .expect("publishes");
    // 500 ms + 1 s + 2 s of backoff.
    assert!(started.elapsed() >= Duration::from_millis(3500));

    let rig = rig_again();
    rig.server.with(|state| state.throttle = 100);
    let error = rig.client.publish(leaf(), &source("a", &[])).await;
    assert_eq!(error.map(|_| ()), Err(PublishError::Throttled));
    assert_eq!(rig.server.log().len(), 4, "four tries, then give up");
}

#[tokio::test(start_paused = true)]
async fn a_signed_call_retried_after_throttling_signs_again() {
    let rig = rig();
    let id = leaf();
    rig.client
        .publish(id, &source("a", &[]))
        .await
        .expect("publishes");
    rig.server.with(|state| state.throttle = 2);
    rig.client
        .publish(id, &source("b", &[]))
        .await
        .expect("updates");
}

#[tokio::test(start_paused = true)]
async fn our_own_quota_refusal_is_not_retried() {
    let rig = rig();
    let id = leaf();
    rig.client
        .publish(id, &source("a", &[]))
        .await
        .expect("publishes");
    rig.server.with(|state| state.quota_refusals = 1);
    let before = rig.server.log().len();
    let error = rig.client.publish(id, &source("b", &[])).await;
    assert!(matches!(
        error,
        Err(PublishError::Rejected {
            code: ErrorCode::QuotaExceeded,
            ..
        })
    ));
    assert_eq!(rig.server.log().len(), before + 1);
}

#[tokio::test(start_paused = true)]
async fn a_missing_answer_is_retried_then_reported() {
    let rig = rig();
    rig.server.with(|state| state.offline = 2);
    rig.client
        .publish(leaf(), &source("a", &[]))
        .await
        .expect("publishes");

    let rig = rig_again();
    let id = leaf();
    rig.client
        .publish(id, &source("a", &[]))
        .await
        .expect("publishes");
    rig.server.with(|state| state.offline = 2);
    rig.client
        .publish(id, &source("b", &[]))
        .await
        .expect("signed call retried");
    rig.server.with(|state| state.offline = 2);
    rig.client
        .unpublish(id, false)
        .await
        .expect("unsigned call retried");

    let rig = rig_again();
    rig.server.with(|state| state.offline = 100);
    let error = rig.client.publish(leaf(), &source("a", &[])).await;
    assert_eq!(
        error.map(|_| ()),
        Err(PublishError::Network("offline".into()))
    );
}

#[tokio::test(start_paused = true)]
async fn a_signed_call_without_answer_gives_up() {
    let rig = rig();
    let id = leaf();
    rig.client
        .publish(id, &source("a", &[]))
        .await
        .expect("publishes");
    rig.server.with(|state| state.offline = 100);
    let error = rig.client.publish(id, &source("b", &[])).await;
    assert_eq!(
        error.map(|_| ()),
        Err(PublishError::Network("offline".into()))
    );
}

#[tokio::test(start_paused = true)]
async fn s3_hiccups_are_retried_then_reported() {
    let rig = rig();
    rig.server.with(|state| state.s3_unavailable = 2);
    rig.client
        .publish(leaf(), &source("a", &[b"img"]))
        .await
        .expect("publishes");

    let rig = rig_again();
    rig.server.with(|state| state.s3_unavailable = 100);
    let error = rig.client.publish(leaf(), &source("a", &[])).await;
    assert!(matches!(error, Err(PublishError::Protocol(detail)) if detail.contains("503")));
}

// ── What breaks the contract ──────────────────────────────────────────────

#[tokio::test(start_paused = true)]
async fn an_upload_for_an_unknown_object_is_refused() {
    let rig = rig();
    rig.server.with(|state| {
        state.bogus_upload = Some(Upload {
            key: "elsewhere/x.jpg".into(),
            url: format!("{S3}elsewhere/x.jpg"),
            headers: BTreeMap::new(),
        })
    });
    let error = rig.client.publish(leaf(), &source("a", &[])).await;
    assert!(matches!(error, Err(PublishError::Protocol(detail)) if detail.contains("unknown")));
}

#[tokio::test(start_paused = true)]
async fn a_signed_length_that_disagrees_with_the_bytes_is_refused() {
    let rig = rig();
    let id = leaf();
    rig.client
        .publish(id, &source("a", &[]))
        .await
        .expect("publishes");
    let page = rig
        .client
        .publication_for_leaf(id)
        .expect("ok")
        .expect("kept")
        .page_id;
    rig.server.with(|state| {
        state.bogus_upload = Some(Upload {
            key: page.clone(),
            url: format!("{S3}{page}"),
            headers: BTreeMap::from([("Content-Length".into(), "1".into())]),
        })
    });
    let error = rig.client.publish(id, &source("b", &[])).await;
    assert!(
        matches!(error, Err(PublishError::Protocol(detail)) if detail.contains("signed length"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_page_over_the_limits_is_refused_before_the_manifest() {
    let rig = rig();
    let images: Vec<Vec<u8>> = (0..101u32).map(|i| i.to_le_bytes().to_vec()).collect();
    let source = Source {
        text: "many".into(),
        images,
    };
    let id = leaf();
    let error = rig.client.publish(id, &source).await;
    assert!(matches!(error, Err(PublishError::PageTooLarge(_))));
    assert_eq!(
        rig.client.publication_for_leaf(id),
        Ok(None),
        "a reserved, never filled page is not shown as published"
    );
    let log = rig.server.log();
    assert!(!log.iter().any(|line| line.starts_with("PUT")));
    assert!(
        log.last()
            .is_some_and(|line| line.starts_with("DELETE /pages/")),
        "the hollow reservation is deleted, not just forgotten: {log:?}"
    );
    assert!(rig.server.with(|state| state.pages.is_empty()));
}

/// Renders like `Source`, but can cut the network or fail one leaf, and
/// records what each leaf saw of the published pages.
struct TreeSource {
    server: FakeServer,
    fail: Option<Uuid>,
    cut_network_on_failure: bool,
    seen: StdMutex<Vec<(Uuid, Vec<Uuid>)>>,
}

impl TreeSource {
    fn new(server: &FakeServer) -> Self {
        Self {
            server: server.clone(),
            fail: None,
            cut_network_on_failure: false,
            seen: StdMutex::new(Vec::new()),
        }
    }
}

impl PageSource for TreeSource {
    fn render(
        &self,
        leaf_id: Uuid,
        page_id: &str,
        published: &HashMap<Uuid, String>,
    ) -> Result<RenderedPage, PublishError> {
        let mut linked: Vec<Uuid> = published.keys().copied().collect();
        linked.sort();
        self.seen.lock().expect("seen").push((leaf_id, linked));
        if self.fail == Some(leaf_id) {
            if self.cut_network_on_failure {
                self.server.with(|state| state.offline = 100);
            }
            return Err(PublishError::Render("broken leaf".into()));
        }
        Ok(RenderedPage::new(
            format!("<p>{leaf_id} on {page_id}</p>").into_bytes(),
        ))
    }
}

fn stored(rig: &Rig, leaf_id: Uuid) -> Publication {
    rig.keychain
        .publications()
        .expect("reads")
        .into_iter()
        .find(|known| known.leaf_id == leaf_id)
        .expect("kept")
}

#[tokio::test(start_paused = true)]
async fn a_sub_page_tree_is_published_children_first_and_taken_down_together() {
    let rig = rig();
    let (root, child, grandchild, independent) = (leaf(), leaf(), leaf(), leaf());
    let source = TreeSource::new(&rig.server);
    rig.client
        .publish(independent, &source)
        .await
        .expect("published on its own");

    let outcome = rig
        .client
        .publish_tree(root, &[grandchild, child, independent], &source)
        .await
        .expect("publishes the tree");
    assert_eq!(outcome.subpages, 3);
    let order: Vec<Uuid> = source
        .seen
        .lock()
        .expect("seen")
        .iter()
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(order, [independent, grandchild, child, independent, root]);
    let root_saw = source.seen.lock().expect("seen")[4].1.clone();
    for sub in [child, grandchild, independent] {
        assert!(root_saw.contains(&sub), "the parent links to its sub-pages");
    }
    assert_eq!(stored(&rig, child).published_with, Some(root));
    assert_eq!(stored(&rig, grandchild).published_with, Some(root));
    assert_eq!(stored(&rig, independent).published_with, None);
    assert!(stored(&rig, root).has_content);
    assert_eq!(
        rig.client.published_with(root).map(|list| list.len()),
        Ok(2)
    );

    let removed = rig.client.unpublish(root, true).await.expect("unpublishes");
    assert_eq!(removed, 3);
    let left: Vec<Uuid> = rig
        .keychain
        .publications()
        .expect("reads")
        .iter()
        .map(|known| known.leaf_id)
        .collect();
    assert_eq!(left, [independent], "a page published on its own stays");
}

#[tokio::test(start_paused = true)]
async fn a_failure_in_the_tree_stops_it_and_unpublishing_the_root_alone_keeps_the_rest() {
    let rig = rig();
    let (root, child, broken) = (leaf(), leaf(), leaf());
    let mut source = TreeSource::new(&rig.server);
    source.fail = Some(broken);
    let error = rig
        .client
        .publish_tree(root, &[child, broken], &source)
        .await;
    assert_eq!(
        error.map(|_| ()),
        Err(PublishError::Render("broken leaf".into()))
    );
    assert!(
        rig.client
            .publication_for_leaf(root)
            .expect("reads")
            .is_none()
    );
    assert!(
        rig.client
            .publication_for_leaf(broken)
            .expect("reads")
            .is_none()
    );
    assert!(stored(&rig, child).has_content);

    source.fail = None;
    rig.client
        .publish_tree(root, &[child, broken], &source)
        .await
        .expect("the next try completes it");
    assert_eq!(rig.client.unpublish(root, false).await, Ok(1));
    assert_eq!(
        rig.client.published_with(root).map(|list| list.len()),
        Ok(2)
    );
}

#[tokio::test(start_paused = true)]
async fn a_reservation_the_delete_cannot_reach_is_swept_later() {
    let rig = rig();
    let id = leaf();
    let mut source = TreeSource::new(&rig.server);
    source.fail = Some(id);
    source.cut_network_on_failure = true;
    let error = rig.client.publish(id, &source).await;
    assert!(matches!(error, Err(PublishError::Render(_))));
    let hollow = stored(&rig, id);
    assert!(!hollow.has_content, "kept, hollow, for the sweep");
    assert!(hollow.reserved_at > 0);

    // A content page is never swept, and a fresh reservation is not either.
    rig.server.with(|state| state.offline = 0);
    let live = leaf();
    rig.client
        .publish(live, &TreeSource::new(&rig.server))
        .await
        .expect("publishes");
    assert_eq!(
        rig.client.sweep_abandoned(Duration::from_secs(3600)).await,
        Ok(0)
    );
    assert_eq!(rig.client.sweep_abandoned(Duration::ZERO).await, Ok(1));
    assert!(
        rig.client
            .publication_for_leaf(id)
            .expect("reads")
            .is_none()
    );
    assert!(
        rig.client
            .publication_for_leaf(live)
            .expect("reads")
            .is_some()
    );
    assert!(
        rig.server
            .log()
            .contains(&format!("DELETE /pages/{}", hollow.page_id))
    );
}

#[tokio::test(start_paused = true)]
async fn a_sweep_that_cannot_reach_the_server_keeps_the_reservation() {
    let rig = rig();
    let id = leaf();
    let mut source = TreeSource::new(&rig.server);
    source.fail = Some(id);
    source.cut_network_on_failure = true;
    let _ = rig.client.publish(id, &source).await;
    assert_eq!(rig.client.sweep_abandoned(Duration::ZERO).await, Ok(0));
    assert!(
        rig.client
            .publication_for_leaf(id)
            .expect("reads")
            .is_some()
    );
    let unconfigured = PublishClient::new(
        "",
        FakeServer::default(),
        Arc::new(FakeAttest::default()),
        Arc::new(FakeKeychain::default()),
    );
    assert_eq!(
        unconfigured.sweep_abandoned(Duration::ZERO).await,
        Err(PublishError::NotConfigured)
    );
}

#[test]
fn the_clock_can_be_set() {
    fn fixed() -> u64 {
        42
    }
    let client = PublishClient::new(
        API,
        FakeServer::default(),
        Arc::new(FakeAttest::default()),
        Arc::new(FakeKeychain::default()),
    )
    .with_clock(fixed);
    assert_eq!((client.clock)(), 42);
    assert!(system_clock() > 1_700_000_000);
}

#[tokio::test(start_paused = true)]
async fn an_unconfigured_build_lists_but_does_not_call() {
    let server = FakeServer::default();
    let client = PublishClient::new(
        " ",
        server.clone(),
        Arc::new(FakeAttest::default()),
        Arc::new(FakeKeychain::default()),
    );
    assert!(!client.is_configured());
    assert_eq!(client.publications(), Ok(Vec::new()));
    assert_eq!(
        client.publish(leaf(), &source("a", &[])).await.map(|_| ()),
        Err(PublishError::NotConfigured)
    );
    assert_eq!(
        client.unpublish(leaf(), false).await,
        Err(PublishError::NotConfigured)
    );
    assert!(server.log().is_empty());
}

#[test]
fn replies_name_what_went_wrong() {
    let ok = HttpResponse {
        status: 200,
        body: Vec::new(),
    };
    assert!(matches!(
        Reply::Success(ok).into_error(),
        PublishError::Protocol(_)
    ));
    assert!(matches!(
        classify(HttpResponse {
            status: 502,
            body: b"<html>".to_vec()
        }),
        Reply::Unexpected { status: 502 }
    ));
    assert_eq!(
        Reply::Unexpected { status: 502 }.into_error(),
        PublishError::Protocol("HTTP 502".into())
    );
    assert!(matches!(
        classify(api_error("storage_full")).into_error(),
        PublishError::Rejected {
            code: ErrorCode::StorageFull,
            ..
        }
    ));
    let delays: Vec<_> = (0..3)
        .map(|retry| RetryPolicy::default().delay_before(retry))
        .collect();
    assert_eq!(
        delays,
        [
            Duration::from_millis(500),
            Duration::from_secs(1),
            Duration::from_secs(2)
        ]
    );
    let custom = PublishClient::new(
        API,
        FakeServer::default(),
        Arc::new(FakeAttest::default()),
        Arc::new(FakeKeychain::default()),
    )
    .with_retry(RetryPolicy {
        attempts: 1,
        first_delay: Duration::ZERO,
    });
    assert_eq!(custom.retry.attempts, 1);
}
