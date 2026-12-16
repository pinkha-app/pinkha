//! A local stand-in for `pinkha-api` and its S3 bucket, implementing
//! PUBLISH-API.md with `ATTEST_MODE=off`: App Attest is not verified
//! cryptographically, but the headers must be there and the key registered.
//! The test attestors sign by echoing the client data hash, which the mock
//! checks, so the client's `clientDataHash` is proved right too.
//!
//! Presigned URLs point back at this server (`/s3/<key>`), which checks the
//! signed headers exactly as S3 would: same Content-Type, Content-Length and
//! `x-amz-checksum-sha256`.

#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, post, put};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use publish_api::{
    ASSERTION_HEADER, ATTEST_KEY_HEADER, AssetKind, ErrorCode, Limits, Manifest, PutPageResponse,
    RegisterKeyRequest, Upload, client_data_hash, is_page_id,
};
use ring::digest::{SHA256, digest};

#[derive(Default)]
pub struct MockPage {
    pub token: String,
    pub manifest: Option<Manifest>,
    /// S3 key → the bytes it holds.
    pub objects: HashMap<String, Vec<u8>>,
}

#[derive(Default)]
pub struct MockState {
    pub keys: HashSet<String>,
    pub challenges: HashSet<String>,
    pub pages: HashMap<String, MockPage>,
    /// `"<METHOD> <path>"` for every request, in order.
    pub log: Vec<String>,
    /// Key ids that sent each signed request, in order.
    pub signers: Vec<String>,
    next: u64,
    /// The next N API calls answer API Gateway's own 429.
    pub throttle: u32,
}

#[derive(Clone)]
pub struct Mock {
    pub state: Arc<Mutex<MockState>>,
    pub base: String,
}

impl Mock {
    pub fn with<R>(&self, f: impl FnOnce(&mut MockState) -> R) -> R {
        f(&mut self.state.lock().expect("mock state"))
    }

    pub fn log(&self) -> Vec<String> {
        self.with(|state| state.log.clone())
    }
}

fn sha256(bytes: &[u8]) -> Vec<u8> {
    digest(&SHA256, bytes).as_ref().to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn error(code: ErrorCode) -> Response {
    let status = StatusCode::from_u16(code.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let body = serde_json::json!({ "error": code, "message": "mock" });
    (status, axum::Json(body)).into_response()
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

type Shared = Arc<Mutex<MockState>>;

struct Ctx {
    state: Shared,
    base: String,
}

/// Checks the App Attest headers of a signed route (`ATTEST_MODE=off`).
fn check_assertion(
    state: &mut MockState,
    headers: &HeaderMap,
    method: &str,
    path: &str,
    body: &[u8],
) -> Option<Response> {
    let (Some(key), Some(assertion)) = (
        header(headers, ATTEST_KEY_HEADER),
        header(headers, ASSERTION_HEADER),
    ) else {
        return Some(error(ErrorCode::AttestRequired));
    };
    if !state.keys.contains(key) {
        return Some(error(ErrorCode::AttestKeyUnknown));
    }
    let expected = client_data_hash(method, path, body);
    if STANDARD.decode(assertion).ok().as_deref() != Some(&expected[..]) {
        return Some(error(ErrorCode::AttestInvalid));
    }
    state.signers.push(key.to_string());
    None
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    header(headers, "authorization").and_then(|value| value.strip_prefix("Bearer "))
}

/// Logs the request and answers API Gateway's own 429 when asked to.
fn gate(state: &mut MockState, method: &Method, path: &str) -> Option<Response> {
    state.log.push(format!("{method} {path}"));
    if state.throttle > 0 {
        state.throttle -= 1;
        let body = serde_json::json!({ "message": "Too Many Requests" });
        return Some((StatusCode::TOO_MANY_REQUESTS, axum::Json(body)).into_response());
    }
    None
}

async fn challenge(State(ctx): State<Arc<Ctx>>) -> Response {
    let mut state = ctx.state.lock().expect("state");
    if let Some(response) = gate(&mut state, &Method::POST, "/attest/challenge") {
        return response;
    }
    state.next += 1;
    let challenge = STANDARD.encode(sha256(&state.next.to_le_bytes()));
    state.challenges.insert(challenge.clone());
    axum::Json(serde_json::json!({ "challenge": challenge, "expires_in": 300 })).into_response()
}

async fn register(State(ctx): State<Arc<Ctx>>, body: Bytes) -> Response {
    let mut state = ctx.state.lock().expect("state");
    if let Some(response) = gate(&mut state, &Method::POST, "/attest/keys") {
        return response;
    }
    let Ok(request) = serde_json::from_slice::<RegisterKeyRequest>(&body) else {
        return error(ErrorCode::PayloadInvalid);
    };
    // As the real server: a key id is standard base64, like Apple's.
    if STANDARD.decode(&request.key_id).is_err() {
        return error(ErrorCode::AttestationInvalid);
    }
    if !state.challenges.remove(&request.challenge) {
        return error(ErrorCode::ChallengeInvalid);
    }
    // The test attestation is `<key id>:<hex sha256(challenge bytes)>`.
    let raw = STANDARD.decode(&request.challenge).unwrap_or_default();
    let expected = format!("{}:{}", request.key_id, hex(&sha256(&raw)));
    if STANDARD.decode(&request.attestation).ok() != Some(expected.into_bytes()) {
        return error(ErrorCode::AttestationInvalid);
    }
    state.keys.insert(request.key_id);
    StatusCode::NO_CONTENT.into_response()
}

async fn create_page(State(ctx): State<Arc<Ctx>>, headers: HeaderMap, body: Bytes) -> Response {
    let mut state = ctx.state.lock().expect("state");
    if let Some(response) = gate(&mut state, &Method::POST, "/pages") {
        return response;
    }
    if let Some(response) = check_assertion(&mut state, &headers, "POST", "/pages", &body) {
        return response;
    }
    state.next += 1;
    let alphabet = b"abcdefghijklmnopqrstuvwxyz234567";
    let seed = sha256(&state.next.to_be_bytes());
    let page_id: String = seed[..26]
        .iter()
        .map(|b| alphabet[usize::from(b % 32)] as char)
        .collect();
    let token_body: String = sha256(&seed)
        .iter()
        .chain(seed.iter())
        .take(43)
        .map(|b| {
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"[usize::from(b % 64)]
                as char
        })
        .collect();
    let token = format!("pkp_{token_body}");
    state.pages.insert(
        page_id.clone(),
        MockPage {
            token: token.clone(),
            ..MockPage::default()
        },
    );
    let url = format!("{}/view/{page_id}", ctx.base);
    (
        StatusCode::CREATED,
        axum::Json(serde_json::json!({ "page_id": page_id, "token": token, "url": url })),
    )
        .into_response()
}

fn presigned(
    base: &str,
    key: String,
    size: u64,
    sha_hex: &str,
    content_type: &str,
    cache: &str,
) -> Upload {
    let raw: Vec<u8> = (0..sha_hex.len() / 2)
        .filter_map(|i| u8::from_str_radix(&sha_hex[i * 2..i * 2 + 2], 16).ok())
        .collect();
    Upload {
        url: format!("{base}/s3/{key}?X-Amz-Signature=mock"),
        key,
        headers: BTreeMap::from([
            ("Content-Type".into(), content_type.into()),
            ("Content-Length".into(), size.to_string()),
            ("Cache-Control".into(), cache.into()),
            ("x-amz-checksum-sha256".into(), STANDARD.encode(raw)),
        ]),
    }
}

async fn page(
    State(ctx): State<Arc<Ctx>>,
    method: Method,
    Path(page_id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut state = ctx.state.lock().expect("state");
    let path = format!("/pages/{page_id}");
    if let Some(response) = gate(&mut state, &method, &path) {
        return response;
    }
    if !is_page_id(&page_id) {
        return error(ErrorCode::PageNotFound);
    }
    if method == Method::PUT
        && let Some(response) = check_assertion(&mut state, &headers, "PUT", &path, &body)
    {
        return response;
    }
    let Some(page) = state.pages.get_mut(&page_id) else {
        return error(ErrorCode::PageNotFound);
    };
    if bearer(&headers) != Some(page.token.as_str()) {
        return error(ErrorCode::TokenInvalid);
    }
    if method == Method::DELETE {
        state.pages.remove(&page_id);
        return StatusCode::NO_CONTENT.into_response();
    }
    if method != Method::PUT {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let Ok(manifest) = serde_json::from_slice::<Manifest>(&body) else {
        return error(ErrorCode::PayloadInvalid);
    };
    if let Err(invalid) = manifest.validate(&Limits::default()) {
        return error(invalid.code());
    }
    // Images no longer listed are deleted right away, as the server does.
    let listed: HashSet<String> = manifest
        .assets
        .iter()
        .map(|asset| format!("{page_id}/{}", asset.name))
        .collect();
    page.objects
        .retain(|key, _| key == &page_id || listed.contains(key));

    let mut uploads = Vec::new();
    if page.objects.get(&page_id).map(|html| hex(&sha256(html)))
        != Some(manifest.html.sha256.clone())
    {
        uploads.push(presigned(
            &ctx.base,
            page_id.clone(),
            manifest.html.size,
            &manifest.html.sha256,
            publish_api::HTML_CONTENT_TYPE,
            publish_api::HTML_CACHE_CONTROL,
        ));
    }
    for asset in &manifest.assets {
        let key = format!("{page_id}/{}", asset.name);
        if !page.objects.contains_key(&key) {
            let kind = asset
                .kind()
                .map(AssetKind::content_type)
                .unwrap_or("image/jpeg");
            uploads.push(presigned(
                &ctx.base,
                key,
                asset.size,
                &asset.sha256,
                kind,
                publish_api::ASSET_CACHE_CONTROL,
            ));
        }
    }
    page.manifest = Some(manifest);
    let response = PutPageResponse {
        url: format!("{}/view/{page_id}", ctx.base),
        uploads,
        expires_in: 900,
    };
    axum::Json(response).into_response()
}

/// The bucket: accepts a PUT only with the exact signed headers.
async fn s3(
    State(ctx): State<Arc<Ctx>>,
    method: Method,
    Path(key): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut state = ctx.state.lock().expect("state");
    state.log.push(format!("S3 {method} {key}"));
    if method != Method::PUT {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let page_id = key.split('/').next().unwrap_or_default().to_string();
    let Some(page) = state.pages.get_mut(&page_id) else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let Some(manifest) = &page.manifest else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let (content_type, cache) = if key == page_id {
        (
            publish_api::HTML_CONTENT_TYPE,
            publish_api::HTML_CACHE_CONTROL,
        )
    } else {
        let name = key.trim_start_matches(&format!("{page_id}/")).to_string();
        let Some(asset) = manifest.assets.iter().find(|asset| asset.name == name) else {
            return StatusCode::FORBIDDEN.into_response();
        };
        (
            asset.kind().map(AssetKind::content_type).unwrap_or(""),
            publish_api::ASSET_CACHE_CONTROL,
        )
    };
    let checksum = STANDARD.encode(sha256(&body));
    let signed_ok = header(&headers, "content-type") == Some(content_type)
        && header(&headers, "cache-control") == Some(cache)
        && header(&headers, "content-length") == Some(body.len().to_string().as_str())
        && header(&headers, "x-amz-checksum-sha256") == Some(checksum.as_str());
    if !signed_ok {
        return StatusCode::FORBIDDEN.into_response();
    }
    page.objects.insert(key, body.to_vec());
    StatusCode::OK.into_response()
}

async fn view(State(ctx): State<Arc<Ctx>>, Path(page_id): Path<String>) -> Response {
    let state = ctx.state.lock().expect("state");
    match state
        .pages
        .get(&page_id)
        .and_then(|page| page.objects.get(&page_id))
    {
        Some(html) => (StatusCode::OK, html.clone()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Starts the mock on an ephemeral port of the current Tokio runtime.
pub async fn start() -> Mock {
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .await
        .expect("binds");
    let address = listener.local_addr().expect("address");
    let base = format!("http://{address}");
    let state: Shared = Arc::default();
    let ctx = Arc::new(Ctx {
        state: state.clone(),
        base: base.clone(),
    });
    let app = Router::new()
        .route("/attest/challenge", post(challenge))
        .route("/attest/keys", post(register))
        .route("/pages", post(create_page))
        .route("/pages/{id}", any(page))
        .route("/s3/{*key}", put(s3))
        .route("/view/{id}", any(view))
        .with_state(ctx);
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Mock { state, base }
}

/// Starts the mock on a runtime of its own thread, for tests that call the
/// blocking FFI (which runs its own runtime).
pub fn start_on_own_thread() -> Mock {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(async move {
            let mock = start().await;
            let _ = sender.send(mock);
            std::future::pending::<()>().await;
        });
    });
    receiver.recv().expect("mock started")
}
