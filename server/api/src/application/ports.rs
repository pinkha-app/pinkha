//! What the use cases need from the outside world, in their own terms.

use async_trait::async_trait;
use publish_api::{AssetEntry, Upload};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError(pub String);

/// A registered App Attest key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRecord {
    /// As the app sends it: standard base64 of SHA256(public key).
    pub key_id: String,
    /// Uncompressed P-256 point, 65 bytes.
    pub public_key: Vec<u8>,
    /// The last assertion counter seen; the next must exceed it.
    pub counter: u32,
    pub created_at: i64,
}

/// What a page currently stores in the bucket.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Content {
    pub html_sha256: Option<String>,
    pub assets: Vec<AssetEntry>,
    pub bytes: u64,
    pub objects: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRecord {
    pub page_id: String,
    pub token_sha256: String,
    /// The key that reserved the page; quotas of later calls go to the caller.
    pub key_id: String,
    pub created_at: i64,
    pub updated_at: i64,
    /// Bumped by every content change: the guard of a concurrent update.
    pub version: u64,
    pub content: Content,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestKind {
    Create,
    Put,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertPage {
    Inserted,
    IdTaken,
    KeyFull,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplaceContent {
    Replaced,
    Conflict,
    StorageFull,
}

/// The hard cap of the whole service: past it, nothing more is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlobalCaps {
    pub max_bytes: u64,
    pub max_objects: u64,
}

#[async_trait]
pub trait Store: Send + Sync {
    async fn put_challenge(&self, challenge: &str, expires_at: i64) -> Result<(), StoreError>;
    /// Consumes the challenge; `false` if it never existed, was used, or expired.
    async fn take_challenge(&self, challenge: &str, now: i64) -> Result<bool, StoreError>;
    /// `false` if the key is already registered.
    async fn insert_key(&self, key: &KeyRecord) -> Result<bool, StoreError>;
    async fn key(&self, key_id: &str) -> Result<Option<KeyRecord>, StoreError>;
    /// Stores `counter` if it exceeds the stored one; `false` otherwise.
    async fn advance_counter(&self, key_id: &str, counter: u32) -> Result<bool, StoreError>;
    /// Counts one request of `kind` against the key's quota for `day`;
    /// `false` if `max` is already reached.
    async fn count_request(
        &self,
        key_id: &str,
        kind: RequestKind,
        day: &str,
        max: u32,
    ) -> Result<bool, StoreError>;
    async fn insert_page(
        &self,
        page: &PageRecord,
        max_live_per_key: u32,
    ) -> Result<InsertPage, StoreError>;
    async fn page(&self, page_id: &str) -> Result<Option<PageRecord>, StoreError>;
    /// Replaces the content if the page is still at `expected_version`, and
    /// moves the global totals by the difference, within `caps`.
    async fn replace_content(
        &self,
        page: &PageRecord,
        new: &Content,
        now: i64,
        caps: GlobalCaps,
    ) -> Result<ReplaceContent, StoreError>;
    /// Removes the page, frees its share of the global totals and of its
    /// creator's live pages.
    async fn remove_page(&self, page: &PageRecord) -> Result<(), StoreError>;
}

/// How an object must be uploaded: every field ends up signed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectSpec {
    pub content_type: &'static str,
    pub cache_control: &'static str,
    pub size: u64,
    pub sha256_hex: String,
}

#[async_trait]
pub trait Objects: Send + Sync {
    async fn presign_put(
        &self,
        key: &str,
        spec: &ObjectSpec,
        expires_in: u32,
    ) -> Result<Upload, StoreError>;
    async fn delete(&self, keys: &[String]) -> Result<(), StoreError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttestFailure(pub String);

/// App Attest, as the server checks it (Apple, « Validating apps that connect
/// to your server »).
pub trait AttestVerifier: Send + Sync {
    /// Checks an attestation for `key_id` made over SHA256(`challenge`);
    /// returns the key's public key.
    fn verify_attestation(
        &self,
        attestation: &[u8],
        challenge: &[u8],
        key_id: &[u8],
        now: i64,
    ) -> Result<Vec<u8>, AttestFailure>;
    /// Checks an assertion over `client_data_hash`; returns its counter. The
    /// caller compares it with the stored one.
    fn verify_assertion(
        &self,
        assertion: &[u8],
        client_data_hash: &[u8; 32],
        public_key: &[u8],
    ) -> Result<u32, AttestFailure>;
}

pub trait Clock: Send + Sync {
    fn now(&self) -> i64;
}

pub trait Random: Send + Sync {
    fn fill(&self, buffer: &mut [u8]) -> Result<(), StoreError>;
}
