//! Stand-ins for the platform in publishing tests: an App Attest service
//! that signs by echoing the client data hash (what the mock checks), and an
//! in-memory Keychain. Each implements the flow's port and the FFI's foreign
//! trait, so the same fake serves both layers.

#![allow(dead_code)]

use std::collections::HashSet;
use std::sync::Mutex;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use pinkha::application::publish::{AppAttest, AttestFailure, Publication, PublicationStore};
use pinkha::{
    AppAttestProvider, AttestError, CleanImage, ImageCleanError, KeychainError,
    PublishImageCleaner, PublishKeychain, StoredPublication,
};
use ring::digest::{SHA256, digest};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, Default)]
pub struct EchoAttest {
    pub unsupported: bool,
    pub generated: Mutex<u32>,
    /// Keys the platform lost (`DCError.invalidKey`).
    pub lost: Mutex<HashSet<String>>,
}

impl EchoAttest {
    pub fn unsupported() -> Self {
        Self {
            unsupported: true,
            ..Self::default()
        }
    }

    /// The id of the `n`th key, standard base64 like Apple's.
    pub fn key_id(n: u32) -> String {
        STANDARD.encode(format!("key-{n}"))
    }

    fn key(&self) -> String {
        let mut generated = self.generated.lock().expect("generated");
        *generated += 1;
        Self::key_id(*generated)
    }

    /// The fake attestation: `<key id>:<hex of the hash>`.
    fn attestation(key_id: &str, hash: &[u8]) -> Vec<u8> {
        format!("{key_id}:{}", hex(hash)).into_bytes()
    }

    fn is_lost(&self, key_id: &str) -> bool {
        self.lost.lock().expect("lost").contains(key_id)
    }
}

impl AppAttest for EchoAttest {
    fn is_supported(&self) -> bool {
        !self.unsupported
    }
    fn generate_key(&self) -> Result<String, AttestFailure> {
        Ok(self.key())
    }
    fn attest_key(&self, key_id: &str, hash: &[u8; 32]) -> Result<Vec<u8>, AttestFailure> {
        Ok(Self::attestation(key_id, hash))
    }
    fn generate_assertion(&self, key_id: &str, hash: &[u8; 32]) -> Result<Vec<u8>, AttestFailure> {
        if self.is_lost(key_id) {
            return Err(AttestFailure::InvalidKey("lost".into()));
        }
        Ok(hash.to_vec())
    }
}

impl AppAttestProvider for EchoAttest {
    fn is_supported(&self) -> bool {
        !self.unsupported
    }
    fn generate_key(&self) -> Result<String, AttestError> {
        if self.unsupported {
            return Err(AttestError::Unsupported);
        }
        Ok(self.key())
    }
    fn attest_key(&self, key_id: String, hash: Vec<u8>) -> Result<Vec<u8>, AttestError> {
        Ok(Self::attestation(&key_id, &hash))
    }
    fn generate_assertion(&self, key_id: String, hash: Vec<u8>) -> Result<Vec<u8>, AttestError> {
        if self.is_lost(&key_id) {
            return Err(AttestError::InvalidKey {
                detail: "lost".into(),
            });
        }
        Ok(hash)
    }
}

#[derive(Debug, Default)]
pub struct MemoryKeychain {
    pub key: Mutex<Option<String>>,
    pub items: Mutex<Vec<StoredPublication>>,
}

impl MemoryKeychain {
    pub fn key(&self) -> Option<String> {
        self.key.lock().expect("key").clone()
    }
}

impl PublishKeychain for MemoryKeychain {
    fn attest_key_id(&self) -> Result<Option<String>, KeychainError> {
        Ok(self.key())
    }
    fn set_attest_key_id(&self, key_id: Option<String>) -> Result<(), KeychainError> {
        *self.key.lock().expect("key") = key_id;
        Ok(())
    }
    fn publications(&self) -> Result<Vec<StoredPublication>, KeychainError> {
        Ok(self.items.lock().expect("items").clone())
    }
    fn save_publication(&self, publication: StoredPublication) -> Result<(), KeychainError> {
        let mut items = self.items.lock().expect("items");
        items.retain(|item| item.page_id != publication.page_id);
        items.push(publication);
        Ok(())
    }
    fn remove_publication(&self, page_id: String) -> Result<(), KeychainError> {
        self.items
            .lock()
            .expect("items")
            .retain(|item| item.page_id != page_id);
        Ok(())
    }
}

impl PublicationStore for MemoryKeychain {
    fn attest_key_id(&self) -> Result<Option<String>, String> {
        Ok(self.key())
    }
    fn set_attest_key_id(&self, key_id: Option<&str>) -> Result<(), String> {
        *self.key.lock().map_err(|e| e.to_string())? = key_id.map(str::to_string);
        Ok(())
    }
    fn publications(&self) -> Result<Vec<Publication>, String> {
        Ok(self
            .items
            .lock()
            .map_err(|e| e.to_string())?
            .iter()
            .filter_map(|item| {
                // This fake's own state format: `with content reserved`.
                let mut meta = item.meta.split(' ');
                let with = meta.next().and_then(|with| with.parse().ok());
                let content = meta.next() != Some("hollow");
                let reserved = meta.next().and_then(|at| at.parse().ok()).unwrap_or(0);
                Some(Publication {
                    page_id: item.page_id.clone(),
                    leaf_id: item.leaf_id.parse().ok()?,
                    token: item.token.clone(),
                    url: item.url.clone(),
                    published_with: with,
                    has_content: content,
                    reserved_at: reserved,
                })
            })
            .collect())
    }
    fn save_publication(&self, publication: &Publication) -> Result<(), String> {
        PublishKeychain::save_publication(
            self,
            StoredPublication {
                page_id: publication.page_id.clone(),
                leaf_id: publication.leaf_id.to_string(),
                token: publication.token.clone(),
                url: publication.url.clone(),
                meta: format!(
                    "{} {} {}",
                    publication
                        .published_with
                        .map(|with| with.to_string())
                        .unwrap_or_else(|| "-".into()),
                    if publication.has_content {
                        "content"
                    } else {
                        "hollow"
                    },
                    publication.reserved_at
                ),
            },
        )
        .map_err(|e| e.to_string())
    }
    fn remove_publication(&self, page_id: &str) -> Result<(), String> {
        PublishKeychain::remove_publication(self, page_id.to_string()).map_err(|e| e.to_string())
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(digest(&SHA256, bytes).as_ref())
}

/// A stand-in for `VaultImageEncoder`: removes every `GPS:…;` segment of
/// the bytes, turns a `.heic` into a `.jpg`, and refuses an image marked
/// `STUCK-GPS`.
#[derive(Debug, Default)]
pub struct MarkerCleaner {
    pub calls: Mutex<u32>,
}

impl PublishImageCleaner for MarkerCleaner {
    fn clean(&self, data: Vec<u8>, file_extension: String) -> Result<CleanImage, ImageCleanError> {
        *self.calls.lock().expect("calls") += 1;
        if data.windows(9).any(|window| window == b"STUCK-GPS") {
            return Err(ImageCleanError::LocationNotRemovable);
        }
        let mut cleaned = Vec::with_capacity(data.len());
        let mut i = 0;
        while i < data.len() {
            if data[i..].starts_with(b"GPS:") {
                match data[i..].iter().position(|&b| b == b';') {
                    Some(end) => i += end + 1,
                    None => break,
                }
            } else {
                cleaned.push(data[i]);
                i += 1;
            }
        }
        let file_extension = if file_extension == "heic" {
            "jpg".to_string()
        } else {
            file_extension
        };
        Ok(CleanImage {
            data: cleaned,
            file_extension,
        })
    }
}
