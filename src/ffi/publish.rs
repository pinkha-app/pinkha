//! Publishing a leaf to the web, for the app (PUBLISH-API.md).
//!
//! Rust runs the flow and its HTTP (`reqwest` on the process-wide Tokio
//! runtime, the extractors' pattern); the host provides what only the
//! platform can do, through two foreign traits: App Attest
//! ([`AppAttestProvider`]) and the Keychain ([`PublishKeychain`]).
//!
//! Every [`Publisher`] method that talks to the server blocks until it is
//! done: call it off the main thread (`Task.detached`), like the imports.
//! Foreign methods are called on that same thread and may block on Apple's
//! completion handlers; they never call back into Rust.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use publish_api::ErrorCode;
use uuid::Uuid;

use super::PinkhaApi;
use super::extractors::tokio_runtime;
use super::validation::{parse_uuid, validate_string};
use crate::application::publish::{
    self as flow, AppAttest, AttestFailure, PageSource, Publication, PublicationStore,
    PublishClient, RenderedPage, plain_page::render_plain_page, shared_signing_lock,
};
use crate::application::use_cases;
use crate::infrastructure::publish_http::ReqwestTransport;

// ── Foreign: App Attest ───────────────────────────────────────────────────

#[derive(Debug)]
pub enum AttestError {
    Unsupported,
    InvalidKey { detail: String },
    Failed { detail: String },
}

impl std::fmt::Display for AttestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => write!(f, "App Attest unsupported"),
            Self::InvalidKey { detail } => write!(f, "invalid key: {detail}"),
            Self::Failed { detail } => write!(f, "{detail}"),
        }
    }
}

impl std::error::Error for AttestError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for AttestError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed {
            detail: format!("unexpected host error: {}", error.reason),
        }
    }
}

/// `DCAppAttestService`, implemented by the host. See `pinkha.udl`.
#[uniffi::trait_interface]
pub trait AppAttestProvider: Send + Sync + std::fmt::Debug {
    fn is_supported(&self) -> bool;
    fn generate_key(&self) -> Result<String, AttestError>;
    fn attest_key(&self, key_id: String, client_data_hash: Vec<u8>)
    -> Result<Vec<u8>, AttestError>;
    fn generate_assertion(
        &self,
        key_id: String,
        client_data_hash: Vec<u8>,
    ) -> Result<Vec<u8>, AttestError>;
}

struct ForeignAttest(Arc<dyn AppAttestProvider>);

impl From<AttestError> for AttestFailure {
    fn from(error: AttestError) -> Self {
        match error {
            AttestError::Unsupported => Self::Unsupported,
            AttestError::InvalidKey { detail } => Self::InvalidKey(detail),
            AttestError::Failed { detail } => Self::Failed(detail),
        }
    }
}

impl AppAttest for ForeignAttest {
    fn is_supported(&self) -> bool {
        self.0.is_supported()
    }
    fn generate_key(&self) -> Result<String, AttestFailure> {
        Ok(self.0.generate_key()?)
    }
    fn attest_key(&self, key_id: &str, hash: &[u8; 32]) -> Result<Vec<u8>, AttestFailure> {
        Ok(self.0.attest_key(key_id.to_string(), hash.to_vec())?)
    }
    fn generate_assertion(&self, key_id: &str, hash: &[u8; 32]) -> Result<Vec<u8>, AttestFailure> {
        Ok(self
            .0
            .generate_assertion(key_id.to_string(), hash.to_vec())?)
    }
}

// ── Foreign: Keychain ─────────────────────────────────────────────────────

#[derive(Debug)]
pub enum KeychainError {
    Failed { detail: String },
}

impl std::fmt::Display for KeychainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self::Failed { detail } = self;
        write!(f, "{detail}")
    }
}

impl std::error::Error for KeychainError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for KeychainError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed {
            detail: format!("unexpected host error: {}", error.reason),
        }
    }
}

/// One page token, as the synchronized Keychain keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredPublication {
    pub page_id: String,
    pub leaf_id: String,
    pub token: String,
    pub url: String,
}

/// The Keychain, implemented by the host. See `pinkha.udl`.
#[uniffi::trait_interface]
pub trait PublishKeychain: Send + Sync + std::fmt::Debug {
    fn attest_key_id(&self) -> Result<Option<String>, KeychainError>;
    fn set_attest_key_id(&self, key_id: Option<String>) -> Result<(), KeychainError>;
    fn publications(&self) -> Result<Vec<StoredPublication>, KeychainError>;
    fn save_publication(&self, publication: StoredPublication) -> Result<(), KeychainError>;
    fn remove_publication(&self, page_id: String) -> Result<(), KeychainError>;
}

struct ForeignKeychain(Arc<dyn PublishKeychain>);

impl PublicationStore for ForeignKeychain {
    fn attest_key_id(&self) -> Result<Option<String>, String> {
        self.0.attest_key_id().map_err(|error| error.to_string())
    }
    fn set_attest_key_id(&self, key_id: Option<&str>) -> Result<(), String> {
        self.0
            .set_attest_key_id(key_id.map(str::to_string))
            .map_err(|error| error.to_string())
    }
    /// An item whose leaf id is not a UUID was not written by Pinkha's
    /// publishing: it is skipped, not an error.
    fn publications(&self) -> Result<Vec<Publication>, String> {
        Ok(self
            .0
            .publications()
            .map_err(|error| error.to_string())?
            .into_iter()
            .filter_map(|stored| {
                Some(Publication {
                    leaf_id: Uuid::parse_str(&stored.leaf_id).ok()?,
                    page_id: stored.page_id,
                    token: stored.token,
                    url: stored.url,
                })
            })
            .collect())
    }
    fn save_publication(&self, publication: &Publication) -> Result<(), String> {
        self.0
            .save_publication(StoredPublication {
                page_id: publication.page_id.clone(),
                leaf_id: publication.leaf_id.to_string(),
                token: publication.token.clone(),
                url: publication.url.clone(),
            })
            .map_err(|error| error.to_string())
    }
    fn remove_publication(&self, page_id: &str) -> Result<(), String> {
        self.0
            .remove_publication(page_id.to_string())
            .map_err(|error| error.to_string())
    }
}

// ── Returned types and errors ─────────────────────────────────────────────

/// The documented error codes of the API (PUBLISH-API § 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishErrorCode {
    PayloadInvalid,
    AttestRequired,
    AttestInvalid,
    AttestCounter,
    AttestKeyUnknown,
    AttestationInvalid,
    ChallengeInvalid,
    TokenInvalid,
    PageNotFound,
    TooLarge,
    UnsupportedType,
    QuotaExceeded,
    StorageFull,
    Internal,
}

impl From<ErrorCode> for PublishErrorCode {
    fn from(code: ErrorCode) -> Self {
        match code {
            ErrorCode::PayloadInvalid => Self::PayloadInvalid,
            ErrorCode::AttestRequired => Self::AttestRequired,
            ErrorCode::AttestInvalid => Self::AttestInvalid,
            ErrorCode::AttestCounter => Self::AttestCounter,
            ErrorCode::AttestKeyUnknown => Self::AttestKeyUnknown,
            ErrorCode::AttestationInvalid => Self::AttestationInvalid,
            ErrorCode::ChallengeInvalid => Self::ChallengeInvalid,
            ErrorCode::TokenInvalid => Self::TokenInvalid,
            ErrorCode::PageNotFound => Self::PageNotFound,
            ErrorCode::TooLarge => Self::TooLarge,
            ErrorCode::UnsupportedType => Self::UnsupportedType,
            ErrorCode::QuotaExceeded => Self::QuotaExceeded,
            ErrorCode::StorageFull => Self::StorageFull,
            ErrorCode::Internal => Self::Internal,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishError {
    NotConfigured,
    AttestUnavailable,
    Attest {
        detail: String,
    },
    Keychain {
        detail: String,
    },
    Network {
        detail: String,
    },
    Throttled,
    Rejected {
        code: PublishErrorCode,
        detail: String,
    },
    PageTooLarge {
        detail: String,
    },
    NotPublished,
    Render {
        detail: String,
    },
    Protocol {
        detail: String,
    },
}

impl std::fmt::Display for PublishError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for PublishError {}

impl From<flow::PublishError> for PublishError {
    fn from(error: flow::PublishError) -> Self {
        use flow::PublishError as E;
        match error {
            E::NotConfigured => Self::NotConfigured,
            E::AttestUnavailable => Self::AttestUnavailable,
            E::Attest(detail) => Self::Attest { detail },
            E::Keychain(detail) => Self::Keychain { detail },
            E::Network(detail) => Self::Network { detail },
            E::Throttled => Self::Throttled,
            E::Rejected { code, message } => Self::Rejected {
                code: code.into(),
                detail: message,
            },
            E::PageTooLarge(error) => Self::PageTooLarge {
                detail: error.to_string(),
            },
            E::NotPublished => Self::NotPublished,
            E::Render(detail) => Self::Render { detail },
            E::Protocol(detail) => Self::Protocol { detail },
        }
    }
}

impl From<super::PinkhaError> for PublishError {
    fn from(error: super::PinkhaError) -> Self {
        Self::Render {
            detail: error.to_string(),
        }
    }
}

/// A published leaf, without its token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicationFfi {
    pub leaf_id: String,
    pub page_id: String,
    pub url: String,
}

impl From<Publication> for PublicationFfi {
    fn from(publication: Publication) -> Self {
        Self {
            leaf_id: publication.leaf_id.to_string(),
            page_id: publication.page_id,
            url: publication.url,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishOutcomeFfi {
    pub page_id: String,
    pub url: String,
    pub first_publish: bool,
    pub uploaded_images: u32,
    pub skipped_images: u32,
    pub uploaded_html: bool,
}

fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

// ── The page of a leaf ────────────────────────────────────────────────────

/// Until the reading renderer (`render_page`) lands, the plain page.
struct LeafPage<'a> {
    api: &'a PinkhaApi,
    leaf_id: Uuid,
    images_dir: PathBuf,
}

/// Reads an image block's file. A name that is not a bare file name
/// (`../`, a path) is not read.
fn read_image(dir: &Path, file: &str) -> Option<Vec<u8>> {
    let bare = Path::new(file).file_name().is_some_and(|name| name == file);
    if !bare {
        return None;
    }
    std::fs::read(dir.join(file)).ok()
}

impl PageSource for LeafPage<'_> {
    fn render(
        &self,
        page_id: &str,
        linked: &std::collections::HashMap<Uuid, String>,
    ) -> Result<RenderedPage, flow::PublishError> {
        let leaf = use_cases::get_leaf(&self.api.uow(), self.leaf_id)
            .map_err(|error| flow::PublishError::Render(error.to_string()))?;
        Ok(render_plain_page(&leaf, page_id, linked, &|file| {
            read_image(&self.images_dir, file)
        }))
    }
}

// ── The facade ────────────────────────────────────────────────────────────

pub struct Publisher {
    client: PublishClient<ReqwestTransport>,
}

impl Publisher {
    /// `base_url`: the API's address (`PINKHA_API_URL`). Empty: this build
    /// lists and forgets publications but cannot publish.
    pub fn new(
        base_url: String,
        attest: Arc<dyn AppAttestProvider>,
        keychain: Arc<dyn PublishKeychain>,
    ) -> Result<Self, PublishError> {
        validate_string(&base_url, "base_url").map_err(PublishError::from)?;
        let transport =
            ReqwestTransport::new().map_err(|detail| PublishError::Network { detail })?;
        let client = PublishClient::new(
            &base_url,
            transport,
            Arc::new(ForeignAttest(attest)),
            Arc::new(ForeignKeychain(keychain)),
        )
        .with_signing_lock(shared_signing_lock());
        Ok(Self { client })
    }

    pub fn is_configured(&self) -> bool {
        self.client.is_configured()
    }

    /// Publishes the leaf, or updates its page. Blocks: call off the main
    /// thread. Images are read from `images_dir`.
    pub fn publish(
        &self,
        api: Arc<PinkhaApi>,
        leaf_id: String,
        images_dir: String,
    ) -> Result<PublishOutcomeFfi, PublishError> {
        validate_string(&images_dir, "images_dir")?;
        let leaf_id = parse_uuid(&leaf_id)?;
        let source = LeafPage {
            api: &api,
            leaf_id,
            images_dir: PathBuf::from(images_dir),
        };
        let outcome = tokio_runtime().block_on(self.client.publish(leaf_id, &source))?;
        Ok(PublishOutcomeFfi {
            page_id: outcome.page_id,
            url: outcome.url,
            first_publish: outcome.first_publish,
            uploaded_images: count(outcome.uploaded_images),
            skipped_images: count(outcome.skipped_images),
            uploaded_html: outcome.uploaded_html,
        })
    }

    /// Removes the leaf's page with its token only. Blocks.
    pub fn unpublish(&self, leaf_id: String) -> Result<(), PublishError> {
        let leaf_id = parse_uuid(&leaf_id)?;
        Ok(tokio_runtime().block_on(self.client.unpublish(leaf_id))?)
    }

    pub fn publications(&self) -> Result<Vec<PublicationFfi>, PublishError> {
        Ok(self
            .client
            .publications()?
            .into_iter()
            .map(PublicationFfi::from)
            .collect())
    }

    pub fn publication_for_leaf(
        &self,
        leaf_id: String,
    ) -> Result<Option<PublicationFfi>, PublishError> {
        let leaf_id = parse_uuid(&leaf_id)?;
        Ok(self
            .client
            .publication_for_leaf(leaf_id)?
            .map(PublicationFfi::from))
    }

    /// Drops the token without asking the server (after `token_invalid`).
    pub fn forget_publication(&self, leaf_id: String) -> Result<(), PublishError> {
        let leaf_id = parse_uuid(&leaf_id)?;
        Ok(self.client.forget(leaf_id)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_errors_become_errors_not_panics() {
        let attest: AttestError = uniffi::UnexpectedUniFFICallbackError::new("boom").into();
        assert!(attest.to_string().contains("boom"));
        let keychain: KeychainError = uniffi::UnexpectedUniFFICallbackError::new("bang").into();
        assert!(keychain.to_string().contains("bang"));
        assert_eq!(
            AttestFailure::from(AttestError::Unsupported),
            AttestFailure::Unsupported
        );
        assert!(!AttestError::Unsupported.to_string().is_empty());
        assert!(
            AttestError::InvalidKey { detail: "k".into() }
                .to_string()
                .contains('k')
        );
    }

    #[test]
    fn every_code_crosses_the_boundary() {
        let codes = [
            (ErrorCode::PayloadInvalid, PublishErrorCode::PayloadInvalid),
            (ErrorCode::AttestRequired, PublishErrorCode::AttestRequired),
            (ErrorCode::AttestInvalid, PublishErrorCode::AttestInvalid),
            (ErrorCode::AttestCounter, PublishErrorCode::AttestCounter),
            (
                ErrorCode::AttestKeyUnknown,
                PublishErrorCode::AttestKeyUnknown,
            ),
            (
                ErrorCode::AttestationInvalid,
                PublishErrorCode::AttestationInvalid,
            ),
            (
                ErrorCode::ChallengeInvalid,
                PublishErrorCode::ChallengeInvalid,
            ),
            (ErrorCode::TokenInvalid, PublishErrorCode::TokenInvalid),
            (ErrorCode::PageNotFound, PublishErrorCode::PageNotFound),
            (ErrorCode::TooLarge, PublishErrorCode::TooLarge),
            (
                ErrorCode::UnsupportedType,
                PublishErrorCode::UnsupportedType,
            ),
            (ErrorCode::QuotaExceeded, PublishErrorCode::QuotaExceeded),
            (ErrorCode::StorageFull, PublishErrorCode::StorageFull),
            (ErrorCode::Internal, PublishErrorCode::Internal),
        ];
        for (inner, ffi) in codes {
            assert_eq!(PublishErrorCode::from(inner), ffi);
        }
    }

    #[test]
    fn every_error_crosses_the_boundary() {
        use flow::PublishError as E;
        let cases = [
            (E::NotConfigured, PublishError::NotConfigured),
            (E::AttestUnavailable, PublishError::AttestUnavailable),
            (E::Throttled, PublishError::Throttled),
            (E::NotPublished, PublishError::NotPublished),
            (
                E::Attest("a".into()),
                PublishError::Attest { detail: "a".into() },
            ),
            (
                E::Keychain("k".into()),
                PublishError::Keychain { detail: "k".into() },
            ),
            (
                E::Network("n".into()),
                PublishError::Network { detail: "n".into() },
            ),
            (
                E::Render("r".into()),
                PublishError::Render { detail: "r".into() },
            ),
            (
                E::Protocol("p".into()),
                PublishError::Protocol { detail: "p".into() },
            ),
        ];
        for (inner, ffi) in cases {
            assert_eq!(PublishError::from(inner), ffi);
        }
        let too_large =
            PublishError::from(E::PageTooLarge(publish_api::ManifestError::TooManyAssets {
                count: 2,
                max: 1,
            }));
        assert!(matches!(too_large, PublishError::PageTooLarge { detail } if detail.contains('2')));
        assert!(!PublishError::Throttled.to_string().is_empty());
    }

    #[test]
    fn only_bare_image_names_are_read() {
        let dir = std::env::temp_dir().join(format!("pinkha-publish-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join("a.jpg"), b"jpeg").expect("write");
        assert_eq!(read_image(&dir, "a.jpg"), Some(b"jpeg".to_vec()));
        assert_eq!(read_image(&dir, "../a.jpg"), None);
        assert_eq!(read_image(&dir, "sub/a.jpg"), None);
        assert_eq!(read_image(&dir, "missing.jpg"), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
