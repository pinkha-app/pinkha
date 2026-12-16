//! The use cases of `utilities/docs/PUBLISH-API.md` § 5, one method each.

use std::collections::HashSet;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use publish_api::{
    ASSET_CACHE_CONTROL, ChallengeResponse, CreatePageResponse, ErrorCode, HTML_CACHE_CONTROL,
    HTML_CONTENT_TYPE, Limits, Manifest, PutPageResponse, RegisterKeyRequest, Upload,
    client_data_hash, is_page_id, is_token,
};

use super::error::ApiError;
use super::ports::{
    AttestVerifier, Clock, Content, GlobalCaps, InsertPage, KeyRecord, ObjectSpec, Objects,
    PageRecord, Random, ReplaceContent, RequestKind, Store,
};
use crate::domain::dates::utc_day;
use crate::domain::ids::{page_id_from, token_digest, token_from};

/// Per-key quotas (§ 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quotas {
    pub creates_per_day: u32,
    pub puts_per_day: u32,
    pub live_pages_per_key: u32,
}

impl Default for Quotas {
    fn default() -> Self {
        Self {
            creates_per_day: 20,
            puts_per_day: 200,
            live_pages_per_key: 200,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Where pages are read, e.g. `pages.pinkha.app`.
    pub pages_host: String,
    pub limits: Limits,
    pub quotas: Quotas,
    pub caps: GlobalCaps,
    pub challenge_ttl: u32,
    pub upload_ttl: u32,
}

impl Settings {
    pub fn new(pages_host: impl Into<String>) -> Self {
        Self {
            pages_host: pages_host.into(),
            limits: Limits::default(),
            quotas: Quotas::default(),
            caps: GlobalCaps {
                max_bytes: 20 * 1024 * 1024 * 1024,
                max_objects: 200_000,
            },
            challenge_ttl: 300,
            upload_ttl: 900,
        }
    }
}

/// The two App Attest headers of a signed request, as received.
#[derive(Debug, Clone, Copy, Default)]
pub struct Signature<'a> {
    pub key_id: Option<&'a str>,
    pub assertion: Option<&'a str>,
}

pub struct Publisher {
    pub store: Arc<dyn Store>,
    pub objects: Arc<dyn Objects>,
    pub attest: Arc<dyn AttestVerifier>,
    pub clock: Arc<dyn Clock>,
    pub random: Arc<dyn Random>,
    pub settings: Settings,
}

fn decode(value: &str, code: ErrorCode, what: &str) -> Result<Vec<u8>, ApiError> {
    STANDARD
        .decode(value)
        .map_err(|_| ApiError::new(code, format!("{what} is not standard base64.")))
}

impl Publisher {
    fn page_url(&self, page_id: &str) -> String {
        format!("https://{}/{page_id}", self.settings.pages_host)
    }

    fn random<const N: usize>(&self) -> Result<[u8; N], ApiError> {
        let mut bytes = [0u8; N];
        self.random.fill(&mut bytes)?;
        Ok(bytes)
    }

    /// `POST /attest/challenge`.
    pub async fn issue_challenge(&self) -> Result<ChallengeResponse, ApiError> {
        let challenge = STANDARD.encode(self.random::<32>()?);
        let expires_at = self.clock.now() + i64::from(self.settings.challenge_ttl);
        self.store.put_challenge(&challenge, expires_at).await?;
        Ok(ChallengeResponse {
            challenge,
            expires_in: self.settings.challenge_ttl,
        })
    }

    /// `POST /attest/keys`.
    pub async fn register_key(&self, request: &RegisterKeyRequest) -> Result<(), ApiError> {
        let invalid = ErrorCode::AttestationInvalid;
        let key_id = decode(&request.key_id, invalid, "key_id")?;
        let attestation = decode(&request.attestation, invalid, "attestation")?;
        let challenge = decode(&request.challenge, ErrorCode::ChallengeInvalid, "challenge")?;
        let now = self.clock.now();
        if !self.store.take_challenge(&request.challenge, now).await? {
            return Err(ApiError::new(
                ErrorCode::ChallengeInvalid,
                "Unknown, used or expired challenge.",
            ));
        }
        let public_key = self
            .attest
            .verify_attestation(&attestation, &challenge, &key_id, now)
            .map_err(|failure| ApiError::new(invalid, failure.0))?;
        let record = KeyRecord {
            key_id: request.key_id.clone(),
            public_key,
            counter: 0,
            created_at: now,
        };
        if !self.store.insert_key(&record).await? {
            return Err(ApiError::new(invalid, "This key is already registered."));
        }
        Ok(())
    }

    /// Checks the assertion of a signed request and moves the key's counter.
    pub async fn authenticate(
        &self,
        method: &str,
        path: &str,
        body: &[u8],
        signature: Signature<'_>,
    ) -> Result<KeyRecord, ApiError> {
        let (Some(key_id), Some(assertion)) = (signature.key_id, signature.assertion) else {
            return Err(ApiError::new(
                ErrorCode::AttestRequired,
                "This request must carry an App Attest assertion.",
            ));
        };
        let assertion = decode(assertion, ErrorCode::AttestInvalid, "assertion")?;
        let Some(mut key) = self.store.key(key_id).await? else {
            return Err(ApiError::new(
                ErrorCode::AttestKeyUnknown,
                "Unknown key: attest a new one.",
            ));
        };
        let counter = self
            .attest
            .verify_assertion(
                &assertion,
                &client_data_hash(method, path, body),
                &key.public_key,
            )
            .map_err(|failure| ApiError::new(ErrorCode::AttestInvalid, failure.0))?;
        let stale = || {
            ApiError::new(
                ErrorCode::AttestCounter,
                "Assertion counter did not increase: send signed requests one at a time.",
            )
        };
        if counter <= key.counter || !self.store.advance_counter(key_id, counter).await? {
            return Err(stale());
        }
        key.counter = counter;
        Ok(key)
    }

    async fn count(&self, key: &KeyRecord, kind: RequestKind) -> Result<(), ApiError> {
        let (max, what) = match kind {
            RequestKind::Create => (self.settings.quotas.creates_per_day, "pages created"),
            RequestKind::Put => (self.settings.quotas.puts_per_day, "updates"),
        };
        let day = utc_day(self.clock.now());
        if self
            .store
            .count_request(&key.key_id, kind, &day, max)
            .await?
        {
            Ok(())
        } else {
            Err(ApiError::new(
                ErrorCode::QuotaExceeded,
                format!("{max} {what} today for this key."),
            ))
        }
    }

    /// `POST /pages`, after [`Self::authenticate`].
    pub async fn create_page(&self, key: &KeyRecord) -> Result<CreatePageResponse, ApiError> {
        self.count(key, RequestKind::Create).await?;
        let token = token_from(self.random::<32>()?);
        let now = self.clock.now();
        // 128 random bits never collide in practice; one retry covers the
        // theory without looping on a broken random source.
        for _ in 0..2 {
            let page_id = page_id_from(self.random::<16>()?);
            let record = PageRecord {
                page_id: page_id.clone(),
                token_sha256: token_digest(&token),
                key_id: key.key_id.clone(),
                created_at: now,
                updated_at: now,
                version: 0,
                content: Content::default(),
            };
            match self
                .store
                .insert_page(&record, self.settings.quotas.live_pages_per_key)
                .await?
            {
                InsertPage::Inserted => {
                    return Ok(CreatePageResponse {
                        url: self.page_url(&page_id),
                        page_id,
                        token,
                    });
                }
                InsertPage::KeyFull => {
                    return Err(ApiError::new(
                        ErrorCode::QuotaExceeded,
                        format!(
                            "{} published pages for this key.",
                            self.settings.quotas.live_pages_per_key
                        ),
                    ));
                }
                InsertPage::IdTaken => continue,
            }
        }
        Err(ApiError::new(
            ErrorCode::Internal,
            "Could not allocate a page id.",
        ))
    }

    async fn owned_page(
        &self,
        page_id: &str,
        bearer: Option<&str>,
    ) -> Result<PageRecord, ApiError> {
        let not_found = || ApiError::new(ErrorCode::PageNotFound, "No such page.");
        if !is_page_id(page_id) {
            return Err(not_found());
        }
        let token = bearer.filter(|t| is_token(t));
        let page = self.store.page(page_id).await?.ok_or_else(not_found)?;
        match token {
            Some(token) if token_digest(token) == page.token_sha256 => Ok(page),
            _ => Err(ApiError::new(
                ErrorCode::TokenInvalid,
                "This token does not own the page.",
            )),
        }
    }

    /// `PUT /pages/{id}`, after [`Self::authenticate`].
    pub async fn put_page(
        &self,
        key: &KeyRecord,
        page_id: &str,
        bearer: Option<&str>,
        body: &[u8],
    ) -> Result<PutPageResponse, ApiError> {
        let manifest: Manifest = serde_json::from_slice(body).map_err(|error| {
            ApiError::new(ErrorCode::PayloadInvalid, format!("Manifest: {error}"))
        })?;
        manifest.validate(&self.settings.limits)?;
        let mut page = self.owned_page(page_id, bearer).await?;
        self.count(key, RequestKind::Put).await?;

        let new = Content {
            html_sha256: Some(manifest.html.sha256.clone()),
            assets: manifest.assets.clone(),
            bytes: manifest.total_size(),
            objects: 1 + manifest.assets.len() as u64,
        };
        // A concurrent update of the same page bumps its version; read again once.
        let mut attempts = 0;
        loop {
            match self
                .store
                .replace_content(&page, &new, self.clock.now(), self.settings.caps)
                .await?
            {
                ReplaceContent::Replaced => break,
                ReplaceContent::StorageFull => {
                    return Err(ApiError::new(
                        ErrorCode::StorageFull,
                        "Publishing is unavailable: storage is full.",
                    ));
                }
                ReplaceContent::Conflict if attempts == 0 => {
                    attempts += 1;
                    page = self.owned_page(page_id, bearer).await?;
                }
                ReplaceContent::Conflict => {
                    return Err(ApiError::new(
                        ErrorCode::Internal,
                        "The page changed during the update, retry.",
                    ));
                }
            }
        }

        let previous: HashSet<&str> = page
            .content
            .assets
            .iter()
            .map(|asset| asset.name.as_str())
            .collect();
        let mut uploads: Vec<Upload> = Vec::new();
        for asset in manifest
            .assets
            .iter()
            .filter(|a| !previous.contains(a.name.as_str()))
        {
            let Some(kind) = asset.kind() else {
                return Err(ApiError::new(
                    ErrorCode::UnsupportedType,
                    asset.name.clone(),
                ));
            };
            let spec = ObjectSpec {
                content_type: kind.content_type(),
                cache_control: ASSET_CACHE_CONTROL,
                size: asset.size,
                sha256_hex: asset.sha256.clone(),
            };
            let object_key = format!("{page_id}/{}", asset.name);
            uploads.push(
                self.objects
                    .presign_put(&object_key, &spec, self.settings.upload_ttl)
                    .await?,
            );
        }
        if page.content.html_sha256.as_deref() != Some(manifest.html.sha256.as_str()) {
            let spec = ObjectSpec {
                content_type: HTML_CONTENT_TYPE,
                cache_control: HTML_CACHE_CONTROL,
                size: manifest.html.size,
                sha256_hex: manifest.html.sha256.clone(),
            };
            uploads.push(
                self.objects
                    .presign_put(page_id, &spec, self.settings.upload_ttl)
                    .await?,
            );
        }

        let kept: HashSet<&str> = manifest.assets.iter().map(|a| a.name.as_str()).collect();
        let gone: Vec<String> = page
            .content
            .assets
            .iter()
            .filter(|asset| !kept.contains(asset.name.as_str()))
            .map(|asset| format!("{page_id}/{}", asset.name))
            .collect();
        if !gone.is_empty() {
            self.objects.delete(&gone).await?;
        }

        Ok(PutPageResponse {
            url: self.page_url(page_id),
            uploads,
            expires_in: self.settings.upload_ttl,
        })
    }

    /// `DELETE /pages/{id}`: the token alone, no App Attest (§ 4.3).
    pub async fn delete_page(&self, page_id: &str, bearer: Option<&str>) -> Result<(), ApiError> {
        let page = self.owned_page(page_id, bearer).await?;
        let mut keys = vec![page_id.to_string()];
        keys.extend(
            page.content
                .assets
                .iter()
                .map(|a| format!("{page_id}/{}", a.name)),
        );
        // Objects first: if this fails, the record stays and a retry finds it.
        self.objects.delete(&keys).await?;
        self.store.remove_page(&page).await?;
        Ok(())
    }
}
