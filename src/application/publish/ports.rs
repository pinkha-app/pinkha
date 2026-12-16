//! What the publishing flow needs from the outside world.

use std::collections::HashMap;
use std::future::Future;

use uuid::Uuid;

use super::error::PublishError;
use super::page::RenderedPage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Post,
    Put,
    Delete,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Delete => "DELETE",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

/// One HTTP exchange. `Err` means no response arrived (offline, timeout,
/// TLS): the message is for logs.
pub trait Transport: Send + Sync {
    fn send(
        &self,
        request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse, String>> + Send;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttestFailure {
    /// No App Attest here: the simulator, or a device without it.
    Unsupported,
    /// The platform no longer knows this key (`DCError.invalidKey`).
    InvalidKey(String),
    Failed(String),
}

/// `DCAppAttestService`, as the flow uses it. Implementations may block
/// (the Swift one waits on Apple's completion handlers); the flow calls them
/// off the main thread.
pub trait AppAttest: Send + Sync {
    fn is_supported(&self) -> bool;
    fn generate_key(&self) -> Result<String, AttestFailure>;
    fn attest_key(
        &self,
        key_id: &str,
        client_data_hash: &[u8; 32],
    ) -> Result<Vec<u8>, AttestFailure>;
    fn generate_assertion(
        &self,
        key_id: &str,
        client_data_hash: &[u8; 32],
    ) -> Result<Vec<u8>, AttestFailure>;
}

/// A page this install, or another device of the same iCloud account, has
/// published. The token is the right to update and unpublish it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Publication {
    pub page_id: String,
    pub leaf_id: Uuid,
    pub token: String,
    pub url: String,
}

/// The Keychain: the App Attest key id (this device only) and the page
/// tokens (synchronized). Errors carry the platform's message, for logs.
pub trait PublicationStore: Send + Sync {
    fn attest_key_id(&self) -> Result<Option<String>, String>;
    fn set_attest_key_id(&self, key_id: Option<&str>) -> Result<(), String>;
    fn publications(&self) -> Result<Vec<Publication>, String>;
    fn save_publication(&self, publication: &Publication) -> Result<(), String>;
    fn remove_publication(&self, page_id: &str) -> Result<(), String>;
}

/// Renders the page of one leaf, once its id is known: images are served
/// under `/<page_id>/<name>`. `published` maps every published leaf to its
/// page id (this one included), so a link to a published leaf becomes a link to its page.
pub trait PageSource {
    fn render(
        &self,
        page_id: &str,
        published: &HashMap<Uuid, String>,
    ) -> Result<RenderedPage, PublishError>;
}
