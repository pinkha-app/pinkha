//! App Attest checks, following Apple's « Validating apps that connect to your
//! server » (developer.apple.com/documentation/devicecheck), steps numbered as
//! there.

use ciborium::Value;
use ring::digest::{SHA256, digest};
use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};
use x509_parser::prelude::{ASN1Time, FromDer, X509Certificate};

use crate::application::ports::{AttestFailure, AttestVerifier};

/// Apple App Attestation Root CA, from
/// https://www.apple.com/certificateauthority/Apple_App_Attestation_Root_CA.pem
/// (downloaded 2026-12-16; SHA-256 fingerprint 1C:B9:82:3B:A2:8B:A6:AD:2D:33:
/// A0:06:94:1D:E2:AE:4F:51:3E:F1:D4:E8:31:B9:F7:E0:FA:7B:62:42:C9:32).
pub const APPLE_ROOT_PEM: &str = include_str!("../../certs/apple-app-attestation-root-ca.pem");

/// Pinkha's App ID: team id + bundle id.
pub const PINKHA_APP_ID: &str = "N49VNC2G57.com.gloiiire.pinkha";

const NONCE_OID: &str = "1.2.840.113635.100.8.2";
const AAGUID_PRODUCTION: &[u8; 16] = b"appattest\0\0\0\0\0\0\0";
const AAGUID_DEVELOPMENT: &[u8; 16] = b"appattestdevelop";

/// Which App Attest environment the server accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    Production,
    /// Debug builds signed with the development entitlement.
    Development,
}

pub struct AppleAppAttest {
    root_der: Vec<u8>,
    app_id_hash: [u8; 32],
    environment: Environment,
}

fn fail(message: impl Into<String>) -> AttestFailure {
    AttestFailure(message.into())
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(digest(&SHA256, bytes).as_ref());
    out
}

/// Decodes the base64 body of a single-certificate PEM.
pub fn pem_to_der(pem: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    let body: String = pem
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .map(str::trim)
        .collect();
    base64::engine::general_purpose::STANDARD.decode(body).ok()
}

fn field<'v>(map: &'v Value, name: &str) -> Option<&'v Value> {
    map.as_map()?
        .iter()
        .find(|(key, _)| key.as_text() == Some(name))
        .map(|(_, value)| value)
}

fn bytes_field<'v>(map: &'v Value, name: &str) -> Result<&'v [u8], AttestFailure> {
    field(map, name)
        .and_then(Value::as_bytes)
        .map(Vec::as_slice)
        .ok_or_else(|| fail(format!("missing {name}")))
}

fn parse_certificate(der: &[u8]) -> Result<X509Certificate<'_>, AttestFailure> {
    X509Certificate::from_der(der)
        .map(|(_, cert)| cert)
        .map_err(|_| fail("bad certificate"))
}

fn decode_cbor(bytes: &[u8]) -> Result<Value, AttestFailure> {
    ciborium::de::from_reader(bytes).map_err(|_| fail("not CBOR"))
}

/// The authenticator data fields the server reads.
struct AuthenticatorData<'a> {
    rp_id_hash: &'a [u8],
    counter: u32,
    /// Present in an attestation, absent in an assertion.
    credential: Option<(&'a [u8], &'a [u8])>,
}

fn parse_authenticator_data(data: &[u8], with_credential: bool) -> Option<AuthenticatorData<'_>> {
    let rp_id_hash = data.get(..32)?;
    let counter = u32::from_be_bytes(data.get(33..37)?.try_into().ok()?);
    let credential = if with_credential {
        let aaguid = data.get(37..53)?;
        let length = usize::from(u16::from_be_bytes(data.get(53..55)?.try_into().ok()?));
        let credential_id = data.get(55..55 + length)?;
        Some((aaguid, credential_id))
    } else {
        None
    };
    Some(AuthenticatorData {
        rp_id_hash,
        counter,
        credential,
    })
}

/// The nonce extension is `SEQUENCE { [1] EXPLICIT OCTET STRING (32) }`; its
/// encoding is fixed, so it is compared byte for byte.
fn nonce_from_extension(value: &[u8]) -> Option<&[u8]> {
    match value {
        [0x30, 0x24, 0xa1, 0x22, 0x04, 0x20, nonce @ ..] if nonce.len() == 32 => Some(nonce),
        _ => None,
    }
}

impl AppleAppAttest {
    pub fn new(root_der: Vec<u8>, app_id: &str, environment: Environment) -> Self {
        Self {
            root_der,
            app_id_hash: sha256(app_id.as_bytes()),
            environment,
        }
    }

    /// Apple's root and Pinkha's App ID.
    pub fn pinkha(environment: Environment) -> Result<Self, AttestFailure> {
        let root =
            pem_to_der(APPLE_ROOT_PEM).ok_or_else(|| fail("bundled Apple root unreadable"))?;
        Ok(Self::new(root, PINKHA_APP_ID, environment))
    }

    fn expected_aaguid(&self) -> &'static [u8; 16] {
        match self.environment {
            Environment::Production => AAGUID_PRODUCTION,
            Environment::Development => AAGUID_DEVELOPMENT,
        }
    }
}

impl AttestVerifier for AppleAppAttest {
    fn verify_attestation(
        &self,
        attestation: &[u8],
        challenge: &[u8],
        key_id: &[u8],
        now: i64,
    ) -> Result<Vec<u8>, AttestFailure> {
        let object = decode_cbor(attestation)?;
        if field(&object, "fmt").and_then(Value::as_text) != Some("apple-appattest") {
            return Err(fail("not an apple-appattest attestation"));
        }
        let statement = field(&object, "attStmt").ok_or_else(|| fail("missing attStmt"))?;
        let chain: Vec<&[u8]> = field(statement, "x5c")
            .and_then(Value::as_array)
            .ok_or_else(|| fail("missing x5c"))?
            .iter()
            .map(|value| value.as_bytes().map(Vec::as_slice))
            .collect::<Option<_>>()
            .ok_or_else(|| fail("x5c holds something else than certificates"))?;
        let [leaf_der, intermediate_der] = chain.as_slice() else {
            return Err(fail(
                "x5c must hold the credential and the intermediate certificate",
            ));
        };
        let auth_data = bytes_field(&object, "authData")?;

        // 1. The chain ends at Apple's root, and every link is valid now.
        let root = parse_certificate(&self.root_der)?;
        let intermediate = parse_certificate(intermediate_der)?;
        let leaf = parse_certificate(leaf_der)?;
        let at = ASN1Time::from_timestamp(now).map_err(|_| fail("bad time"))?;
        if !intermediate.is_ca() {
            return Err(fail("intermediate is not a CA"));
        }
        intermediate
            .verify_signature(Some(root.public_key()))
            .map_err(|_| fail("intermediate not signed by Apple's root"))?;
        leaf.verify_signature(Some(intermediate.public_key()))
            .map_err(|_| fail("credential certificate not signed by the intermediate"))?;
        if !leaf.validity().is_valid_at(at) || !intermediate.validity().is_valid_at(at) {
            return Err(fail("certificate outside its validity period"));
        }

        // 2–4. The nonce in the credential certificate binds authData to the challenge.
        let mut signed = auth_data.to_vec();
        signed.extend_from_slice(&sha256(challenge));
        let nonce = sha256(&signed);
        let extension = leaf
            .extensions()
            .iter()
            .find(|ext| ext.oid.to_id_string() == NONCE_OID)
            .ok_or_else(|| fail("missing nonce extension"))?;
        if nonce_from_extension(extension.value) != Some(nonce.as_slice()) {
            return Err(fail("nonce does not match"));
        }

        // 5. The key id is the hash of the credential's public key.
        let public_key = leaf.public_key().subject_public_key.data.to_vec();
        if sha256(&public_key).as_slice() != key_id {
            return Err(fail("key id does not match the certificate"));
        }

        // 6–9. Authenticator data: our app, a fresh key, the right environment.
        let data =
            parse_authenticator_data(auth_data, true).ok_or_else(|| fail("short authData"))?;
        if data.rp_id_hash != self.app_id_hash {
            return Err(fail("attestation is for another app"));
        }
        if data.counter != 0 {
            return Err(fail("a new key starts at counter 0"));
        }
        let Some((aaguid, credential_id)) = data.credential else {
            return Err(fail("missing attested credential data"));
        };
        if aaguid != self.expected_aaguid() {
            return Err(fail("attestation from the wrong App Attest environment"));
        }
        if credential_id != key_id {
            return Err(fail("credential id does not match the key id"));
        }
        Ok(public_key)
    }

    fn verify_assertion(
        &self,
        assertion: &[u8],
        client_data_hash: &[u8; 32],
        public_key: &[u8],
    ) -> Result<u32, AttestFailure> {
        let object = decode_cbor(assertion)?;
        let signature = bytes_field(&object, "signature")?;
        let auth_data = bytes_field(&object, "authenticatorData")?;
        let mut signed = auth_data.to_vec();
        signed.extend_from_slice(client_data_hash);
        let nonce = sha256(&signed);
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, public_key)
            .verify(&nonce, signature)
            .map_err(|_| fail("bad assertion signature"))?;
        let data =
            parse_authenticator_data(auth_data, false).ok_or_else(|| fail("short authData"))?;
        if data.rp_id_hash != self.app_id_hash {
            return Err(fail("assertion is for another app"));
        }
        Ok(data.counter)
    }
}

/// `ATTEST_MODE=off`: accepts any attestation and any assertion. Local only;
/// the configuration refuses it on Lambda.
pub struct AttestOff {
    counter: std::sync::atomic::AtomicU32,
}

impl AttestOff {
    pub fn new() -> Self {
        Self {
            counter: std::sync::atomic::AtomicU32::new(0),
        }
    }
}

impl Default for AttestOff {
    fn default() -> Self {
        Self::new()
    }
}

impl AttestVerifier for AttestOff {
    fn verify_attestation(
        &self,
        _attestation: &[u8],
        _challenge: &[u8],
        _key_id: &[u8],
        _now: i64,
    ) -> Result<Vec<u8>, AttestFailure> {
        Ok(Vec::new())
    }

    fn verify_assertion(
        &self,
        _assertion: &[u8],
        _client_data_hash: &[u8; 32],
        _public_key: &[u8],
    ) -> Result<u32, AttestFailure> {
        Ok(self
            .counter
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1)
    }
}
