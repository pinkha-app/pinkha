//! The publishing flow: register the App Attest key, reserve a page, send its
//! manifest, upload what the server asks for, unpublish.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use publish_api::{
    ASSERTION_HEADER, ATTEST_KEY_HEADER, ChallengeResponse, CreatePageResponse, ErrorBody,
    ErrorCode, Limits, PutPageResponse, RegisterKeyRequest, Upload, client_data_hash, is_page_id,
    is_token,
};
use ring::digest::{SHA256, digest};
use serde::de::DeserializeOwned;
use tokio::sync::Mutex;
use uuid::Uuid;

use super::error::PublishError;
use super::page::RenderedPage;
use super::ports::{
    AppAttest, AttestFailure, HttpRequest, HttpResponse, Method, PageSource, Publication,
    PublicationStore, Transport,
};

/// How long to insist when no answer comes, or API Gateway throttles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Tries in all, the first included.
    pub attempts: u32,
    /// Wait before the second try; doubled before each next one.
    pub first_delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            attempts: 4,
            first_delay: Duration::from_millis(500),
        }
    }
}

impl RetryPolicy {
    fn delay_before(&self, retry: u32) -> Duration {
        self.first_delay.saturating_mul(2u32.saturating_pow(retry))
    }
}

/// One signed call at a time for the whole process.
///
/// Apple's assertion counter must reach the server in increasing order; two
/// assertions in flight can arrive swapped, and the second is refused
/// (`attest_counter`). An install has a single key, so one lock for the
/// process is one lock per key.
pub fn shared_signing_lock() -> Arc<Mutex<()>> {
    static LOCK: OnceLock<Arc<Mutex<()>>> = OnceLock::new();
    LOCK.get_or_init(|| Arc::new(Mutex::new(()))).clone()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishOutcome {
    pub page_id: String,
    pub url: String,
    /// True when this call reserved the page.
    pub first_publish: bool,
    /// Images sent by this call.
    pub uploaded_images: usize,
    /// Images the server already held, so not sent again.
    pub skipped_images: usize,
    /// Whether the HTML was sent (the server skips an unchanged one).
    pub uploaded_html: bool,
}

/// What a response means for the flow.
enum Reply {
    Success(HttpResponse),
    Api {
        code: ErrorCode,
        message: String,
    },
    /// A 429 without an `error` field: API Gateway's own throttling.
    GatewayThrottle,
    Unexpected {
        status: u16,
    },
}

fn classify(response: HttpResponse) -> Reply {
    if (200..300).contains(&response.status) {
        return Reply::Success(response);
    }
    match serde_json::from_slice::<ErrorBody>(&response.body) {
        Ok(body) => Reply::Api {
            code: body.error,
            message: body.message,
        },
        Err(_) if response.status == 429 => Reply::GatewayThrottle,
        Err(_) => Reply::Unexpected {
            status: response.status,
        },
    }
}

impl Reply {
    fn into_error(self) -> PublishError {
        match self {
            Self::Success(response) => {
                PublishError::Protocol(format!("unexpected status {}", response.status))
            }
            Self::Api { code, message } => PublishError::Rejected { code, message },
            Self::GatewayThrottle => PublishError::Throttled,
            Self::Unexpected { status } => PublishError::Protocol(format!("HTTP {status}")),
        }
    }
}

fn parse<T: DeserializeOwned>(response: &HttpResponse, what: &str) -> Result<T, PublishError> {
    serde_json::from_slice(&response.body)
        .map_err(|error| PublishError::Protocol(format!("{what}: {error}")))
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut hash = [0u8; 32];
    hash.copy_from_slice(digest(&SHA256, bytes).as_ref());
    hash
}

fn header(name: &str, value: impl Into<String>) -> (String, String) {
    (name.to_string(), value.into())
}

pub struct PublishClient<T: Transport> {
    base_url: String,
    transport: T,
    attest: Arc<dyn AppAttest>,
    store: Arc<dyn PublicationStore>,
    signing: Arc<Mutex<()>>,
    retry: RetryPolicy,
    limits: Limits,
}

impl<T: Transport> PublishClient<T> {
    /// `base_url` is the API's address, without a trailing path. Empty: this
    /// build cannot publish, but still lists what is published.
    pub fn new(
        base_url: &str,
        transport: T,
        attest: Arc<dyn AppAttest>,
        store: Arc<dyn PublicationStore>,
    ) -> Self {
        Self {
            base_url: base_url.trim().trim_end_matches('/').to_string(),
            transport,
            attest,
            store,
            signing: Arc::new(Mutex::new(())),
            retry: RetryPolicy::default(),
            limits: Limits::default(),
        }
    }

    pub fn with_signing_lock(mut self, lock: Arc<Mutex<()>>) -> Self {
        self.signing = lock;
        self
    }

    pub fn with_retry(mut self, retry: RetryPolicy) -> Self {
        self.retry = retry;
        self
    }

    pub fn is_configured(&self) -> bool {
        !self.base_url.is_empty()
    }

    // ── What is published ─────────────────────────────────────────────────

    pub fn publications(&self) -> Result<Vec<Publication>, PublishError> {
        self.store.publications().map_err(PublishError::Keychain)
    }

    pub fn publication_for_leaf(&self, leaf_id: Uuid) -> Result<Option<Publication>, PublishError> {
        Ok(self
            .publications()?
            .into_iter()
            .find(|publication| publication.leaf_id == leaf_id))
    }

    /// Drops this leaf's token without asking the server: after
    /// `token_invalid`, the next publish reserves a new page.
    pub fn forget(&self, leaf_id: Uuid) -> Result<(), PublishError> {
        if let Some(publication) = self.publication_for_leaf(leaf_id)? {
            self.store
                .remove_publication(&publication.page_id)
                .map_err(PublishError::Keychain)?;
        }
        Ok(())
    }

    // ── Publish, update, unpublish ────────────────────────────────────────

    /// Publishes `leaf_id`, or updates its page when it already has one.
    pub async fn publish(
        &self,
        leaf_id: Uuid,
        source: &dyn PageSource,
    ) -> Result<PublishOutcome, PublishError> {
        self.require_configured()?;
        if !self.attest.is_supported() {
            return Err(PublishError::AttestUnavailable);
        }
        let (publication, first_publish) = match self.publication_for_leaf(leaf_id)? {
            Some(publication) => (publication, false),
            None => (self.reserve(leaf_id).await?, true),
        };
        let published: HashMap<Uuid, String> = self
            .publications()?
            .into_iter()
            .map(|known| (known.leaf_id, known.page_id))
            .collect();
        let prepared = source
            .render(&publication.page_id, &published)
            .and_then(|page| {
                let manifest = page.manifest();
                manifest
                    .validate(&self.limits)
                    .map_err(PublishError::PageTooLarge)?;
                let body = serde_json::to_vec(&manifest)
                    .map_err(|error| PublishError::Render(error.to_string()))?;
                Ok((page, body))
            });
        let (page, body) = match prepared {
            Ok(prepared) => prepared,
            Err(refusal) => {
                // A page reserved by this call and never filled is not a
                // publication: forget it, so the leaf does not show a link
                // that answers 404. The server keeps nothing worth undoing.
                if first_publish {
                    let _ = self.store.remove_publication(&publication.page_id);
                }
                return Err(refusal);
            }
        };

        let path = format!("/pages/{}", publication.page_id);
        let response = match self
            .signed(Method::Put, &path, body, Some(&publication.token))
            .await
        {
            Err(PublishError::Rejected {
                code: ErrorCode::PageNotFound,
                message,
            }) => {
                // The server no longer has this page: it is unpublished, here too.
                self.store
                    .remove_publication(&publication.page_id)
                    .map_err(PublishError::Keychain)?;
                return Err(PublishError::Rejected {
                    code: ErrorCode::PageNotFound,
                    message,
                });
            }
            other => other?,
        };
        let put: PutPageResponse = parse(&response, "PUT /pages")?;
        let (uploaded_images, uploaded_html) = self
            .upload_all(&publication.page_id, &put.uploads, &page)
            .await?;

        if put.url != publication.url {
            self.store
                .save_publication(&Publication {
                    url: put.url.clone(),
                    ..publication.clone()
                })
                .map_err(PublishError::Keychain)?;
        }
        Ok(PublishOutcome {
            page_id: publication.page_id,
            url: put.url,
            first_publish,
            uploaded_images,
            skipped_images: page.assets().len().saturating_sub(uploaded_images),
            uploaded_html,
        })
    }

    /// Removes the page. Needs the token only — no App Attest — so it works
    /// from any device the synchronized Keychain reaches, the Mac included.
    pub async fn unpublish(&self, leaf_id: Uuid) -> Result<(), PublishError> {
        self.require_configured()?;
        let publication = self
            .publication_for_leaf(leaf_id)?
            .ok_or(PublishError::NotPublished)?;
        let path = format!("/pages/{}", publication.page_id);
        match self
            .call(Method::Delete, &path, Vec::new(), Some(&publication.token))
            .await
        {
            Ok(_)
            | Err(PublishError::Rejected {
                code: ErrorCode::PageNotFound,
                ..
            }) => self
                .store
                .remove_publication(&publication.page_id)
                .map_err(PublishError::Keychain),
            Err(error) => Err(error),
        }
    }

    // ── Steps ─────────────────────────────────────────────────────────────

    fn require_configured(&self) -> Result<(), PublishError> {
        if self.is_configured() {
            Ok(())
        } else {
            Err(PublishError::NotConfigured)
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base_url)
    }

    /// `POST /pages`: reserves an id and keeps its token before anything else
    /// can fail — the token is never shown again.
    async fn reserve(&self, leaf_id: Uuid) -> Result<Publication, PublishError> {
        let response = self
            .signed(Method::Post, "/pages", Vec::new(), None)
            .await?;
        let created: CreatePageResponse = parse(&response, "POST /pages")?;
        if !is_page_id(&created.page_id) || !is_token(&created.token) {
            return Err(PublishError::Protocol(
                "POST /pages: malformed page id or token".into(),
            ));
        }
        let publication = Publication {
            page_id: created.page_id,
            leaf_id,
            token: created.token,
            url: created.url,
        };
        self.store
            .save_publication(&publication)
            .map_err(PublishError::Keychain)?;
        Ok(publication)
    }

    /// Uploads what the server listed: the images first, the HTML last, so
    /// no reader ever gets a page whose images are missing. What it did not
    /// list, it already holds.
    async fn upload_all(
        &self,
        page_id: &str,
        uploads: &[Upload],
        page: &RenderedPage,
    ) -> Result<(usize, bool), PublishError> {
        let mut ordered: Vec<&Upload> = uploads.iter().collect();
        ordered.sort_by_key(|upload| upload.key == page_id);
        let mut images = 0;
        let mut html = false;
        for upload in ordered {
            let bytes = page.bytes_for_key(page_id, &upload.key).ok_or_else(|| {
                PublishError::Protocol(format!("upload for an unknown object {}", upload.key))
            })?;
            self.put_object(upload, bytes).await?;
            if upload.key == page_id {
                html = true;
            } else {
                images += 1;
            }
        }
        Ok((images, html))
    }

    /// `PUT <presigned url>` with exactly the headers the server signed.
    async fn put_object(&self, upload: &Upload, bytes: &[u8]) -> Result<(), PublishError> {
        if let Some((_, length)) = upload
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            && length.parse::<usize>().ok() != Some(bytes.len())
        {
            return Err(PublishError::Protocol(format!(
                "{}: signed length {length}, {} bytes to send",
                upload.key,
                bytes.len()
            )));
        }
        let request = HttpRequest {
            method: Method::Put,
            url: upload.url.clone(),
            headers: upload
                .headers
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect(),
            body: bytes.to_vec(),
        };
        let mut retry = 0;
        loop {
            let outcome = self.transport.send(request.clone()).await;
            let retriable = match &outcome {
                Ok(response) if (200..300).contains(&response.status) => return Ok(()),
                Ok(response) => response.status >= 500,
                Err(_) => true,
            };
            if !retriable || retry + 1 >= self.retry.attempts {
                return Err(match outcome {
                    Ok(response) => PublishError::Protocol(format!(
                        "upload of {} refused: HTTP {}",
                        upload.key, response.status
                    )),
                    Err(detail) => PublishError::Network(detail),
                });
            }
            tokio::time::sleep(self.retry.delay_before(retry)).await;
            retry += 1;
        }
    }

    /// An unsigned call, retried while no answer comes or API Gateway
    /// throttles.
    async fn call(
        &self,
        method: Method,
        path: &str,
        body: Vec<u8>,
        bearer: Option<&str>,
    ) -> Result<HttpResponse, PublishError> {
        let mut headers = Vec::new();
        if !body.is_empty() {
            headers.push(header("Content-Type", "application/json"));
        }
        if let Some(token) = bearer {
            headers.push(header("Authorization", format!("Bearer {token}")));
        }
        let request = HttpRequest {
            method,
            url: self.url(path),
            headers,
            body,
        };
        let mut retry = 0;
        loop {
            let reply = match self.transport.send(request.clone()).await {
                Ok(response) => classify(response),
                Err(_) if retry + 1 < self.retry.attempts => {
                    tokio::time::sleep(self.retry.delay_before(retry)).await;
                    retry += 1;
                    continue;
                }
                Err(detail) => return Err(PublishError::Network(detail)),
            };
            match reply {
                Reply::Success(response) => return Ok(response),
                Reply::GatewayThrottle if retry + 1 < self.retry.attempts => {
                    tokio::time::sleep(self.retry.delay_before(retry)).await;
                    retry += 1;
                }
                reply => return Err(reply.into_error()),
            }
        }
    }

    /// A call signed with an App Attest assertion. Holds the signing lock
    /// from the assertion to the answer, retries included.
    ///
    /// `attest_key_unknown` (or a key the platform lost) registers a new key
    /// and replays once; `attest_counter` replays once with a fresh
    /// assertion; a throttle or a missing answer is retried with backoff,
    /// each time with a new assertion, since the counter has moved.
    async fn signed(
        &self,
        method: Method,
        path: &str,
        body: Vec<u8>,
        bearer: Option<&str>,
    ) -> Result<HttpResponse, PublishError> {
        let _turn = self.signing.lock().await;
        let mut key = match self.store.attest_key_id().map_err(PublishError::Keychain)? {
            Some(key) => key,
            None => self.register_key().await?,
        };
        let client_data = client_data_hash(method.as_str(), path, &body);
        let mut rekeyed = false;
        let mut counter_replayed = false;
        let mut retry = 0;
        loop {
            let assertion = match self.attest.generate_assertion(&key, &client_data) {
                Ok(assertion) => assertion,
                Err(AttestFailure::InvalidKey(_)) if !rekeyed => {
                    rekeyed = true;
                    key = self.register_key().await?;
                    continue;
                }
                Err(failure) => return Err(failure.into()),
            };
            let mut headers = vec![
                header(ATTEST_KEY_HEADER, key.clone()),
                header(ASSERTION_HEADER, STANDARD.encode(assertion)),
            ];
            if !body.is_empty() {
                headers.push(header("Content-Type", "application/json"));
            }
            if let Some(token) = bearer {
                headers.push(header("Authorization", format!("Bearer {token}")));
            }
            let request = HttpRequest {
                method,
                url: self.url(path),
                headers,
                body: body.clone(),
            };
            let reply = match self.transport.send(request).await {
                Ok(response) => classify(response),
                Err(_) if retry + 1 < self.retry.attempts => {
                    tokio::time::sleep(self.retry.delay_before(retry)).await;
                    retry += 1;
                    continue;
                }
                Err(detail) => return Err(PublishError::Network(detail)),
            };
            match reply {
                Reply::Success(response) => return Ok(response),
                Reply::Api {
                    code: ErrorCode::AttestKeyUnknown,
                    ..
                } if !rekeyed => {
                    rekeyed = true;
                    key = self.register_key().await?;
                }
                Reply::Api {
                    code: ErrorCode::AttestCounter,
                    ..
                } if !counter_replayed => counter_replayed = true,
                Reply::GatewayThrottle if retry + 1 < self.retry.attempts => {
                    tokio::time::sleep(self.retry.delay_before(retry)).await;
                    retry += 1;
                }
                reply => return Err(reply.into_error()),
            }
        }
    }

    /// Creates a key in the Secure Enclave and has the server register it
    /// (`POST /attest/challenge`, then `POST /attest/keys`). Called with the
    /// signing lock held, so two publishes never register two keys.
    ///
    /// A refused challenge (expired on the way) starts over once, with a new
    /// key too: Apple attests a key once.
    async fn register_key(&self) -> Result<String, PublishError> {
        if !self.attest.is_supported() {
            return Err(PublishError::AttestUnavailable);
        }
        let mut retried = false;
        loop {
            let key_id = self.attest.generate_key()?;
            let response = self
                .call(Method::Post, "/attest/challenge", Vec::new(), None)
                .await?;
            let challenge: ChallengeResponse = parse(&response, "POST /attest/challenge")?;
            let raw = STANDARD
                .decode(&challenge.challenge)
                .map_err(|error| PublishError::Protocol(format!("challenge: {error}")))?;
            let attestation = self.attest.attest_key(&key_id, &sha256(&raw))?;
            let request = RegisterKeyRequest {
                key_id: key_id.clone(),
                attestation: STANDARD.encode(attestation),
                challenge: challenge.challenge,
            };
            let body = serde_json::to_vec(&request)
                .map_err(|error| PublishError::Protocol(error.to_string()))?;
            match self.call(Method::Post, "/attest/keys", body, None).await {
                Ok(_) => {
                    self.store
                        .set_attest_key_id(Some(&key_id))
                        .map_err(PublishError::Keychain)?;
                    return Ok(key_id);
                }
                Err(PublishError::Rejected {
                    code: ErrorCode::ChallengeInvalid,
                    ..
                }) if !retried => retried = true,
                Err(error) => return Err(error),
            }
        }
    }
}

#[cfg(test)]
mod tests;
