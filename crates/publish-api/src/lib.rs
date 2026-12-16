//! The wire contract between the Pinkha app and `pinkha-api`, the publishing
//! Lambda. Both sides depend on this crate, so a change to the contract is one
//! pull request. The prose version, with the reasons, is
//! `utilities/docs/PUBLISH-API.md`.
//!
//! Types only: no I/O, no HTTP client, no AWS.

mod assertion;
mod error;
mod formats;
mod limits;
mod manifest;
mod wire;

pub use assertion::{client_data, client_data_hash};
pub use error::{ErrorBody, ErrorCode};
pub use formats::{AssetKind, PAGE_ID_LEN, TOKEN_LEN, TOKEN_PREFIX, is_page_id, is_token};
pub use limits::Limits;
pub use manifest::{AssetEntry, HtmlEntry, Manifest, ManifestError};
pub use wire::{
    ChallengeResponse, CreatePageResponse, HealthResponse, PutPageResponse, RegisterKeyRequest,
    Upload,
};

/// Header carrying the App Attest key id, as `DCAppAttestService` returns it.
pub const ATTEST_KEY_HEADER: &str = "X-Pinkha-Attest-Key";
/// Header carrying the base64 App Attest assertion of the request.
pub const ASSERTION_HEADER: &str = "X-Pinkha-Assertion";

/// Content type of a published page.
pub const HTML_CONTENT_TYPE: &str = "text/html; charset=utf-8";
/// Cache-Control of a page: short, because an update must show quickly.
pub const HTML_CACHE_CONTROL: &str = "max-age=60";
/// Cache-Control of an image: its name changes with its bytes.
pub const ASSET_CACHE_CONTROL: &str = "public, max-age=31536000, immutable";
