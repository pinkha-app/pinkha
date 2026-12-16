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
    PublishClient, RenderedPage, plain_page::render_plain_page, raster_asset, shared_signing_lock,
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
    ImageLocation {
        file: String,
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
            E::ImageLocation(file) => Self::ImageLocation { file },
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

// ── Foreign: images leave without their location ──────────────────────────

#[derive(Debug)]
pub enum ImageCleanError {
    LocationNotRemovable,
    Failed { detail: String },
}

impl std::fmt::Display for ImageCleanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LocationNotRemovable => write!(f, "location not removable"),
            Self::Failed { detail } => write!(f, "{detail}"),
        }
    }
}

impl std::error::Error for ImageCleanError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for ImageCleanError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed {
            detail: format!("unexpected host error: {}", error.reason),
        }
    }
}

/// An image without location, in the format its bytes really have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanImage {
    pub data: Vec<u8>,
    pub file_extension: String,
}

/// Removes the location from an image before it is published, implemented
/// by the host (`VaultImageEncoder` on iOS). See `pinkha.udl`.
#[uniffi::trait_interface]
pub trait PublishImageCleaner: Send + Sync + std::fmt::Debug {
    fn clean(&self, data: Vec<u8>, file_extension: String) -> Result<CleanImage, ImageCleanError>;
}

// ── The page of a leaf ────────────────────────────────────────────────────

/// Until the reading renderer (`render_page`) lands, the plain page.
struct LeafPage<'a> {
    api: &'a PinkhaApi,
    leaf_id: Uuid,
    images_dir: PathBuf,
    cleaner: &'a dyn PublishImageCleaner,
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

/// An image block's asset, **cleaned before it is named**: every image
/// goes through the host's location check, whatever its origin (an older
/// image, a Notion import, a received `.pinkha`), and its content-addressed
/// name and digest are those of the cleaned bytes — the only bytes that
/// ever leave. A location that cannot be removed refuses the whole page.
fn clean_asset(
    cleaner: &dyn PublishImageCleaner,
    dir: &Path,
    file: &str,
) -> Result<Option<flow::PageAsset>, flow::PublishError> {
    let Some(bytes) = read_image(dir, file) else {
        return Ok(None);
    };
    let extension = file.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
    match cleaner.clean(bytes, extension.to_string()) {
        Ok(clean) => Ok(raster_asset(clean.data, &clean.file_extension)),
        Err(ImageCleanError::LocationNotRemovable) => {
            Err(flow::PublishError::ImageLocation(file.to_string()))
        }
        Err(ImageCleanError::Failed { detail }) => {
            Err(flow::PublishError::Render(format!("{file}: {detail}")))
        }
    }
}

impl LeafPage<'_> {
    fn render_leaf(
        &self,
        page_id: &str,
        linked: &std::collections::HashMap<Uuid, String>,
    ) -> Result<RenderedPage, flow::PublishError> {
        let leaf = use_cases::get_leaf(&self.api.uow(), self.leaf_id)
            .map_err(|error| flow::PublishError::Render(error.to_string()))?;
        render_plain_page(&leaf, page_id, linked, &|file| {
            clean_asset(self.cleaner, &self.images_dir, file)
        })
    }
}

impl PageSource for LeafPage<'_> {
    fn render(
        &self,
        page_id: &str,
        linked: &std::collections::HashMap<Uuid, String>,
    ) -> Result<RenderedPage, flow::PublishError> {
        self.render_leaf(page_id, linked)
    }
}

/// What a page would carry, rendered without the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagePreviewFfi {
    pub html: String,
    pub assets: Vec<PreviewAssetFfi>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewAssetFfi {
    pub name: String,
    pub data: Vec<u8>,
}

// ── The facade ────────────────────────────────────────────────────────────

pub struct Publisher {
    client: PublishClient<ReqwestTransport>,
    cleaner: Arc<dyn PublishImageCleaner>,
}

impl Publisher {
    /// `base_url`: the API's address (`PINKHA_API_URL`). Empty: this build
    /// lists and forgets publications but cannot publish.
    pub fn new(
        base_url: String,
        attest: Arc<dyn AppAttestProvider>,
        keychain: Arc<dyn PublishKeychain>,
        cleaner: Arc<dyn PublishImageCleaner>,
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
        Ok(Self { client, cleaner })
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
            cleaner: self.cleaner.as_ref(),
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

    /// Renders the leaf's page as it would be published — images cleaned
    /// and named — without asking the server. Image `src`s point under
    /// `/preview/`.
    pub fn preview_page(
        &self,
        api: Arc<PinkhaApi>,
        leaf_id: String,
        images_dir: String,
    ) -> Result<PagePreviewFfi, PublishError> {
        validate_string(&images_dir, "images_dir")?;
        let leaf_id = parse_uuid(&leaf_id)?;
        let source = LeafPage {
            api: &api,
            leaf_id,
            images_dir: PathBuf::from(images_dir),
            cleaner: self.cleaner.as_ref(),
        };
        let linked = self
            .client
            .publications()?
            .into_iter()
            .map(|known| (known.leaf_id, known.url))
            .collect();
        let page = source.render_leaf("preview", &linked)?;
        Ok(PagePreviewFfi {
            html: String::from_utf8_lossy(&page.html).into_owned(),
            assets: page
                .assets()
                .iter()
                .map(|asset| PreviewAssetFfi {
                    name: asset.name.clone(),
                    data: asset.bytes.clone(),
                })
                .collect(),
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

    #[derive(Debug)]
    struct Refusing(bool);

    impl PublishImageCleaner for Refusing {
        fn clean(&self, data: Vec<u8>, _: String) -> Result<CleanImage, ImageCleanError> {
            if self.0 {
                Err(ImageCleanError::Failed {
                    detail: "decoder".into(),
                })
            } else {
                Ok(CleanImage {
                    data,
                    file_extension: "avif".into(),
                })
            }
        }
    }

    #[test]
    fn a_cleaner_failure_names_the_file_and_other_formats_stay_home() {
        let dir = std::env::temp_dir().join(format!("pinkha-clean-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join("a.jpg"), b"jpeg").expect("write");
        let failed = clean_asset(&Refusing(true), &dir, "a.jpg");
        assert!(
            matches!(failed, Err(flow::PublishError::Render(detail)) if detail.contains("a.jpg"))
        );
        // Cleaned into a format pages do not carry: left out, not refused.
        assert_eq!(clean_asset(&Refusing(false), &dir, "a.jpg"), Ok(None));
        assert_eq!(clean_asset(&Refusing(true), &dir, "missing.jpg"), Ok(None));
        let host: ImageCleanError = uniffi::UnexpectedUniFFICallbackError::new("oops").into();
        assert!(host.to_string().contains("oops"));
        assert!(!ImageCleanError::LocationNotRemovable.to_string().is_empty());
        assert_eq!(
            PublishError::from(flow::PublishError::ImageLocation("g.jpg".into())),
            PublishError::ImageLocation {
                file: "g.jpg".into()
            }
        );
        let _ = std::fs::remove_dir_all(dir);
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
