use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// `POST /attest/challenge`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeResponse {
    /// 32 random bytes, standard base64. Single use.
    pub challenge: String,
    pub expires_in: u32,
}

/// `POST /attest/keys`. All three in standard base64.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisterKeyRequest {
    pub key_id: String,
    /// The CBOR attestation object from `DCAppAttestService.attestKey`.
    pub attestation: String,
    pub challenge: String,
}

/// `POST /pages` → 201. The only response that ever carries the token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatePageResponse {
    pub page_id: String,
    pub token: String,
    pub url: String,
}

/// `PUT /pages/{id}` → 200.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutPageResponse {
    pub url: String,
    /// Only what S3 does not hold yet. Send the images first, the HTML last.
    pub uploads: Vec<Upload>,
    /// Seconds the presigned URLs stay valid.
    pub expires_in: u32,
}

/// One presigned upload: `PUT url` with exactly `headers`, which are signed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upload {
    /// `<page id>` for the HTML, `<page id>/<name>` for an image.
    pub key: String,
    pub url: String,
    pub headers: BTreeMap<String, String>,
}

/// `GET /health`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: String,
}
