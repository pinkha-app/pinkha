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

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use publish_api::{ErrorCode, Limits};
use uuid::Uuid;

use super::extractors::tokio_runtime;
use super::validation::{parse_uuid, validate_string};
use super::{Backend, PinkhaApi, PinkhaError};
use crate::application::page::{
    self, DiagramPicture, DiagramSource, ImageSource, Language, Medium, PageContext, RenderError,
    VerseCache, linked_leaves, render_page,
};
use crate::application::publish::{
    self as flow, AppAttest, AttestFailure, PageSource, Publication, PublicationStore,
    PublishClient, RenderedPage, shared_signing_lock, subpages_children_first,
};
use crate::application::use_cases;
use crate::domain::aside::plain_for_a_reader;
use crate::domain::verse::VersePassage;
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
    /// The page's state, opaque to the host (`PublicationMeta`): kept on the
    /// same Keychain item as the token, so it travels with it.
    pub meta: String,
}

/// What a Keychain item says about its page besides the token, written by
/// Rust only. On the **item itself** rather than in a local record: it is
/// saved in the same write as the token, it reaches every device the token
/// reaches (so any of them can sweep a hollow reservation), and it cannot
/// disagree with a token that a local file would outlive or miss.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct PublicationMeta {
    /// Leaf whose sub-page tree published this page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    with: Option<Uuid>,
    /// The page's content is up.
    #[serde(default = "content_by_default")]
    content: bool,
    /// Seconds since the Unix epoch.
    #[serde(default)]
    reserved: u64,
}

/// An item without state predates it: a page published by 1.x, with content.
fn content_by_default() -> bool {
    true
}

fn read_meta(meta: &str) -> PublicationMeta {
    serde_json::from_str(meta).unwrap_or(PublicationMeta {
        with: None,
        content: true,
        reserved: 0,
    })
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
                let meta = read_meta(&stored.meta);
                Some(Publication {
                    leaf_id: Uuid::parse_str(&stored.leaf_id).ok()?,
                    page_id: stored.page_id,
                    token: stored.token,
                    url: stored.url,
                    published_with: meta.with,
                    has_content: meta.content,
                    reserved_at: meta.reserved,
                })
            })
            .collect())
    }
    fn save_publication(&self, publication: &Publication) -> Result<(), String> {
        let meta = serde_json::to_string(&PublicationMeta {
            with: publication.published_with,
            content: publication.has_content,
            reserved: publication.reserved_at,
        })
        .map_err(|error| error.to_string())?;
        self.0
            .save_publication(StoredPublication {
                page_id: publication.page_id.clone(),
                leaf_id: publication.leaf_id.to_string(),
                token: publication.token.clone(),
                url: publication.url.clone(),
                meta,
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
    /// Sub-pages published or updated with it.
    pub subpages: u32,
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

/// A diagram drawn by the host for a page. See `pinkha.udl`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramPictureFfi {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub words: String,
}

/// Draws the Mermaid diagrams of a page, implemented by the host: it has the
/// web engine they need. See `pinkha.udl`.
#[uniffi::trait_interface]
pub trait DiagramDrawer: Send + Sync + std::fmt::Debug {
    fn draw(&self, source: String, paper: String, ink: String) -> Option<DiagramPictureFfi>;
}

/// Without a host that draws, a page shows the source of its diagrams.
struct HostDiagrams<'a>(Option<&'a dyn DiagramDrawer>);

impl DiagramSource for HostDiagrams<'_> {
    fn diagram(&self, source: &str, paper: &str, ink: &str) -> Option<DiagramPicture> {
        let drawn = self.0?.draw(source.into(), paper.into(), ink.into())?;
        Some(DiagramPicture {
            bytes: drawn.data,
            width: drawn.width,
            height: drawn.height,
            words: drawn.words,
        })
    }
}

// ── The page of a leaf ────────────────────────────────────────────────────

/// The id a preview renders under: images point at `/<this>/<name>`.
const PREVIEW_PAGE_ID: &str = "previewaaaaaaaaaaaaaaaaaaa";

/// A reservation younger than this is left alone by the launch sweep:
/// another device may be filling it right now.
const SWEEP_MIN_AGE_SECS: u64 = 60 * 60;

/// Where the renders of one call find what a leaf alone does not know.
struct LeafPages<'a> {
    api: &'a PinkhaApi,
    images_dir: PathBuf,
    covers_dir: PathBuf,
    cleaner: &'a dyn PublishImageCleaner,
    diagrams: Option<&'a dyn DiagramDrawer>,
    language: Language,
}

/// Reads a file the leaf names from a folder. A name that is not a bare
/// file name (`../`, a path) is not read.
fn read_image(dir: &Path, file: &str) -> Option<Vec<u8>> {
    let bare = Path::new(file).file_name().is_some_and(|name| name == file);
    if !bare {
        return None;
    }
    std::fs::read(dir.join(file)).ok()
}

impl PinkhaApi {
    /// The bytes of a picture a leaf names, where the **active backend**
    /// keeps it: in a vault, `_assets/` (or the vault path the leaf gives);
    /// in the classic library, the images folder, then the covers folder.
    fn picture(&self, file: &str, images_dir: &Path, covers_dir: &Path) -> Option<Vec<u8>> {
        match &self.backend {
            Backend::Vault { store } => store.picture_bytes(file).ok().flatten(),
            Backend::Classic { .. } => {
                read_image(images_dir, file).or_else(|| read_image(covers_dir, file))
            }
        }
    }
}

/// The images of a render, **cleaned before they are named**: every image
/// — block, cover, icon, whatever its origin (an older image, a Notion
/// import, a received `.pinkha`) — goes through the host's location check
/// before `render_page` sees its bytes, so the content-addressed name and
/// digest are those of the cleaned bytes, the only bytes that ever leave.
///
/// `ImageSource` has no error channel: a refusal is kept here, the render
/// sees a missing image, and [`LeafPages::render_leaf`] reports the refusal
/// instead of the render's error.
struct CleanedImages<'a> {
    pages: &'a LeafPages<'a>,
    refusal: RefCell<Option<flow::PublishError>>,
}

impl ImageSource for CleanedImages<'_> {
    fn image(&self, file: &str) -> Option<Vec<u8>> {
        let pages = self.pages;
        let bytes = pages
            .api
            .picture(file, &pages.images_dir, &pages.covers_dir)?;
        let extension = file.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
        match pages.cleaner.clean(bytes, extension.to_string()) {
            Ok(clean) => Some(clean.data),
            Err(error) => {
                let refusal = match error {
                    ImageCleanError::LocationNotRemovable => {
                        flow::PublishError::ImageLocation(file.to_string())
                    }
                    ImageCleanError::Failed { detail } => {
                        flow::PublishError::Render(format!("{file}: {detail}"))
                    }
                };
                self.refusal.borrow_mut().get_or_insert(refusal);
                None
            }
        }
    }
}

/// Published pages (their URLs, from the Keychain) and titles (from the
/// library).
struct KnownLeaves<'a> {
    api: &'a PinkhaApi,
    published: &'a HashMap<Uuid, String>,
}

impl page::LeafPages for KnownLeaves<'_> {
    fn page_url(&self, leaf: Uuid) -> Option<String> {
        self.published.get(&leaf).cloned()
    }
    fn title(&self, leaf: Uuid) -> Option<String> {
        let meta = use_cases::get_leaf_meta(&self.api.uow(), leaf).ok()?;
        Some(plain_for_a_reader(&meta.title))
    }
}

/// The text a verse block stored when it was last fetched is what the page
/// shows: no fresher cache is reachable from here.
struct StoredVerses;

impl VerseCache for StoredVerses {
    fn passage(&self, _reference: &str) -> Option<VersePassage> {
        None
    }
}

fn render_error(error: RenderError) -> flow::PublishError {
    match error {
        RenderError::TooLarge(error) => flow::PublishError::PageTooLarge(error),
        other => flow::PublishError::Render(other.to_string()),
    }
}

impl LeafPages<'_> {
    fn render_leaf(
        &self,
        leaf_id: Uuid,
        page_id: &str,
        published: &HashMap<Uuid, String>,
    ) -> Result<RenderedPage, flow::PublishError> {
        let leaf = use_cases::get_leaf(&self.api.uow(), leaf_id)
            .map_err(|error| flow::PublishError::Render(error.to_string()))?;
        let images = CleanedImages {
            pages: self,
            refusal: RefCell::new(None),
        };
        let leaves = KnownLeaves {
            api: self.api,
            published,
        };
        let context = PageContext {
            page_id,
            images: &images,
            leaves: &leaves,
            verses: &StoredVerses,
            diagrams: &HostDiagrams(self.diagrams),
            language: self.language,
            site_title: None,
            limits: Limits::default(),
            medium: Medium::Web,
        };
        let rendered = render_page(&leaf, &context);
        if let Some(refusal) = images.refusal.into_inner() {
            return Err(refusal);
        }
        let rendered = rendered.map_err(render_error)?;
        let mut page = RenderedPage::new(rendered.html.into_bytes());
        for asset in rendered.assets {
            page.add_asset(flow::PageAsset::new(asset.bytes, asset.kind));
        }
        Ok(page)
    }
}

/// On paper, the page asks for its pictures itself.
struct NoPictures;

impl ImageSource for NoPictures {
    fn image(&self, _file: &str) -> Option<Vec<u8>> {
        None
    }
}

impl PinkhaApi {
    /// The leaf as a page to print, for its writer: on light paper, with its
    /// links to other leaves written out and its comments left out. The
    /// address of a picture is `/picture/<file, percent-encoded>`, for the
    /// host to answer. Waits for the diagrams: call off the main thread.
    pub fn printable_page(
        &self,
        leaf_id: String,
        language: String,
        diagrams: Option<Arc<dyn DiagramDrawer>>,
    ) -> Result<String, PinkhaError> {
        validate_string(&language, "language")?;
        let leaf = use_cases::get_leaf(&self.uow(), parse_uuid(&leaf_id)?)?;
        let context = PageContext {
            page_id: PREVIEW_PAGE_ID,
            images: &NoPictures,
            leaves: &KnownLeaves {
                api: self,
                published: &HashMap::new(),
            },
            verses: &StoredVerses,
            diagrams: &HostDiagrams(diagrams.as_deref()),
            language: Language::from_tag(&language),
            site_title: None,
            limits: Limits::default(),
            medium: Medium::Paper,
        };
        render_page(&leaf, &context)
            .map(|page| page.html)
            .map_err(|error| PinkhaError::InvalidOperation {
                detail: error.to_string(),
            })
    }
}

impl PageSource for LeafPages<'_> {
    fn render(
        &self,
        leaf_id: Uuid,
        page_id: &str,
        published: &HashMap<Uuid, String>,
    ) -> Result<RenderedPage, flow::PublishError> {
        self.render_leaf(leaf_id, page_id, published)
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

/// The pages that cite a leaf, republished after it changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepublishReportFfi {
    pub updated: u32,
    pub failed: u32,
}

// ── The facade ────────────────────────────────────────────────────────────

pub struct Publisher {
    client: PublishClient<ReqwestTransport>,
    cleaner: Arc<dyn PublishImageCleaner>,
    diagrams: Option<Arc<dyn DiagramDrawer>>,
}

impl Publisher {
    /// `base_url`: the API's address (`PINKHA_API_URL`). Empty: this build
    /// lists and forgets publications but cannot publish.
    pub fn new(
        base_url: String,
        attest: Arc<dyn AppAttestProvider>,
        keychain: Arc<dyn PublishKeychain>,
        cleaner: Arc<dyn PublishImageCleaner>,
        diagrams: Option<Arc<dyn DiagramDrawer>>,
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
        Ok(Self {
            client,
            cleaner,
            diagrams,
        })
    }

    pub fn is_configured(&self) -> bool {
        self.client.is_configured()
    }

    fn pages<'a>(
        &'a self,
        api: &'a PinkhaApi,
        images_dir: String,
        covers_dir: String,
        language: &str,
    ) -> Result<LeafPages<'a>, PublishError> {
        validate_string(&images_dir, "images_dir")?;
        validate_string(&covers_dir, "covers_dir")?;
        validate_string(language, "language")?;
        Ok(LeafPages {
            api,
            images_dir: PathBuf::from(images_dir),
            covers_dir: PathBuf::from(covers_dir),
            cleaner: self.cleaner.as_ref(),
            diagrams: self.diagrams.as_deref(),
            language: Language::from_tag(language),
        })
    }

    /// Publishes the leaf, or updates its page; with `with_subpages`, its
    /// whole sub-page tree too, children first. Blocks: call off the main
    /// thread. In the classic library, images are read from `images_dir`
    /// and covers from `covers_dir`; a vault reads its own `_assets/`.
    pub fn publish(
        &self,
        api: Arc<PinkhaApi>,
        leaf_id: String,
        images_dir: String,
        covers_dir: String,
        language: String,
        with_subpages: bool,
    ) -> Result<PublishOutcomeFfi, PublishError> {
        let pages = self.pages(&api, images_dir, covers_dir, &language)?;
        let root = parse_uuid(&leaf_id)?;
        let subpages = if with_subpages {
            subpages_children_first(&api.uow(), root).map_err(|error| PublishError::Render {
                detail: error.to_string(),
            })?
        } else {
            Vec::new()
        };
        let outcome =
            tokio_runtime().block_on(self.client.publish_tree(root, &subpages, &pages))?;
        Ok(PublishOutcomeFfi {
            page_id: outcome.page_id,
            url: outcome.url,
            first_publish: outcome.first_publish,
            uploaded_images: count(outcome.uploaded_images),
            skipped_images: count(outcome.skipped_images),
            uploaded_html: outcome.uploaded_html,
            subpages: count(outcome.subpages),
        })
    }

    /// How many sub-pages the leaf has, at any depth: whether the sheet
    /// offers to publish them.
    pub fn subpage_count(&self, api: Arc<PinkhaApi>, leaf_id: String) -> Result<u32, PublishError> {
        let root = parse_uuid(&leaf_id)?;
        let subpages =
            subpages_children_first(&api.uow(), root).map_err(|error| PublishError::Render {
                detail: error.to_string(),
            })?;
        Ok(count(subpages.len()))
    }

    /// Renders the leaf's page as it would be published — images cleaned
    /// and named — without asking the server.
    pub fn preview_page(
        &self,
        api: Arc<PinkhaApi>,
        leaf_id: String,
        images_dir: String,
        covers_dir: String,
        language: String,
    ) -> Result<PagePreviewFfi, PublishError> {
        let pages = self.pages(&api, images_dir, covers_dir, &language)?;
        let leaf = parse_uuid(&leaf_id)?;
        let published = self
            .client
            .publications()?
            .into_iter()
            .filter(|known| known.has_content)
            .map(|known| (known.leaf_id, known.url))
            .collect();
        let page = pages.render_leaf(leaf, PREVIEW_PAGE_ID, &published)?;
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

    /// Republishes, one after the other, the published pages that link to
    /// one of `changed` — so a link appears when its target is published,
    /// and the mention disappears when it is unpublished. A page that fails
    /// is counted and skipped. Blocks: call off the main thread.
    pub fn republish_citing(
        &self,
        api: Arc<PinkhaApi>,
        changed: Vec<String>,
        images_dir: String,
        covers_dir: String,
        language: String,
    ) -> Result<RepublishReportFfi, PublishError> {
        let pages = self.pages(&api, images_dir, covers_dir, &language)?;
        let changed: Vec<Uuid> = changed
            .iter()
            .map(|id| parse_uuid(id))
            .collect::<Result<_, _>>()?;
        let uow = api.uow();
        let citing: Vec<Uuid> = self
            .client
            .publications()?
            .into_iter()
            .filter(|known| known.has_content && !changed.contains(&known.leaf_id))
            .filter(|known| {
                use_cases::get_leaf(&uow, known.leaf_id).is_ok_and(|leaf| {
                    let linked = linked_leaves(&leaf);
                    changed.iter().any(|id| linked.contains(id))
                })
            })
            .map(|known| known.leaf_id)
            .collect();
        let mut report = RepublishReportFfi {
            updated: 0,
            failed: 0,
        };
        for leaf in citing {
            match tokio_runtime().block_on(self.client.publish(leaf, &pages)) {
                Ok(_) => report.updated += 1,
                Err(_) => report.failed += 1,
            }
        }
        Ok(report)
    }

    /// Removes the leaf's page with its token only; with `with_subpages`,
    /// the sub-pages published together with it too. Returns how many
    /// pages were removed. Blocks.
    pub fn unpublish(&self, leaf_id: String, with_subpages: bool) -> Result<u32, PublishError> {
        let leaf_id = parse_uuid(&leaf_id)?;
        let removed = tokio_runtime().block_on(self.client.unpublish(leaf_id, with_subpages))?;
        Ok(count(removed))
    }

    /// How many sub-pages were published together with the leaf: whether
    /// unpublishing it asks about them.
    pub fn published_with_count(&self, leaf_id: String) -> Result<u32, PublishError> {
        let leaf_id = parse_uuid(&leaf_id)?;
        Ok(count(self.client.published_with(leaf_id)?.len()))
    }

    /// Deletes reservations that never received content (an interrupted
    /// first publish), older than an hour. Call it at launch, off the main
    /// thread. Returns how many were deleted.
    pub fn sweep_abandoned(&self) -> Result<u32, PublishError> {
        self.sweep_abandoned_older_than(SWEEP_MIN_AGE_SECS)
    }

    fn sweep_abandoned_older_than(&self, seconds: u64) -> Result<u32, PublishError> {
        if !self.client.is_configured() {
            return Ok(0);
        }
        let deleted = tokio_runtime().block_on(
            self.client
                .sweep_abandoned(std::time::Duration::from_secs(seconds)),
        )?;
        Ok(count(deleted))
    }

    /// Published leaves: those whose page has content.
    pub fn publications(&self) -> Result<Vec<PublicationFfi>, PublishError> {
        Ok(self
            .client
            .publications()?
            .into_iter()
            .filter(|known| known.has_content)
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
            .filter(|known| known.has_content)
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
    fn a_cleaner_failure_is_kept_and_the_first_refusal_wins() {
        let dir = std::env::temp_dir().join(format!("pinkha-clean-{}", Uuid::new_v4()));
        let covers = dir.join("covers");
        std::fs::create_dir_all(&covers).expect("dir");
        std::fs::write(dir.join("a.jpg"), b"jpeg").expect("write");
        std::fs::write(covers.join("c.png"), b"png").expect("write");

        let api = PinkhaApi::new(":memory:".into()).expect("api");
        let pages = |cleaner: &'static Refusing| LeafPages {
            api: &api,
            images_dir: dir.clone(),
            covers_dir: covers.clone(),
            cleaner,
            diagrams: None,
            language: Language::English,
        };
        static FAILS: Refusing = Refusing(true);
        static PASSES: Refusing = Refusing(false);

        let failing_pages = pages(&FAILS);
        let failing = CleanedImages {
            pages: &failing_pages,
            refusal: RefCell::new(None),
        };
        assert_eq!(failing.image("a.jpg"), None);
        assert_eq!(failing.image("c.png"), None);
        assert_eq!(failing.image("missing.jpg"), None);
        let kept = failing.refusal.into_inner();
        assert!(
            matches!(kept, Some(flow::PublishError::Render(detail)) if detail.contains("a.jpg"))
        );

        // In the classic library a cover is found in the covers folder.
        let passing_pages = pages(&PASSES);
        let passing = CleanedImages {
            pages: &passing_pages,
            refusal: RefCell::new(None),
        };
        assert_eq!(passing.image("c.png"), Some(b"png".to_vec()));
        assert!(passing.refusal.into_inner().is_none());

        let host: ImageCleanError = uniffi::UnexpectedUniFFICallbackError::new("oops").into();
        assert!(host.to_string().contains("oops"));
        assert!(!ImageCleanError::LocationNotRemovable.to_string().is_empty());
        assert_eq!(
            PublishError::from(flow::PublishError::ImageLocation("g.jpg".into())),
            PublishError::ImageLocation {
                file: "g.jpg".into()
            }
        );
        assert!(matches!(
            render_error(RenderError::MissingImage { file: "x".into() }),
            flow::PublishError::Render(_)
        ));
        assert!(matches!(
            render_error(RenderError::TooLarge(
                publish_api::ManifestError::TooManyAssets { count: 2, max: 1 }
            )),
            flow::PublishError::PageTooLarge(_)
        ));
        assert_eq!(StoredVerses.passage("bereshit/bereshit-1"), None);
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
