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
pub mod ports;
pub mod tree;

pub use client::{PublishClient, PublishOutcome, RetryPolicy, shared_signing_lock};
pub use error::PublishError;
pub use page::{PageAsset, RenderedPage};
pub use ports::{
    AppAttest, AttestFailure, HttpRequest, HttpResponse, Method, PageSource, Publication,
    PublicationStore, Transport,
};
pub use tree::subpages_children_first;
