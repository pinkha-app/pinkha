//! Publishing one leaf as a public web page (PINKHA-CLOUD § 6, contract in
//! `utilities/docs/PUBLISH-API.md`).
//!
//! The flow lives here, in Rust: which call comes first, what is retried,
//! which calls are serialized, what is uploaded and in which order. What only
//! the platform can do — App Attest, the Keychain — and the HTTP stack are
//! ports ([`ports`]), so the flow runs unchanged against fakes in tests.

pub mod client;
pub mod error;
pub mod page;
pub mod plain_page;
pub mod ports;

pub use client::{PublishClient, PublishOutcome, RetryPolicy, shared_signing_lock};
pub use error::PublishError;
pub use page::{PageAsset, RenderedPage};
pub use plain_page::{ImageLoader, raster_asset};
pub use ports::{
    AppAttest, AttestFailure, HttpRequest, HttpResponse, Method, PageSource, Publication,
    PublicationStore, Transport,
};
