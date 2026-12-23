//! A fake Apple: its own root and intermediate, and devices whose attestations
//! and assertions have the exact shape of App Attest's. The verifier under
//! test is the production one, given this root instead of Apple's.

#![allow(dead_code)]

use ciborium::Value;
use rcgen::{
    BasicConstraints, CertificateParams, CustomExtension, IsCa, Issuer, KeyPair,
    PKCS_ECDSA_P384_SHA384, date_time_ymd,
};
use ring::digest::{SHA256, digest};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair as _};

pub const APP_ID: &str = "N49VNC2G57.com.gloiiire.pinkha";
pub const PRODUCTION: &[u8; 16] = b"appattest\0\0\0\0\0\0\0";
pub const DEVELOPMENT: &[u8; 16] = b"appattestdevelop";

pub fn sha256(bytes: &[u8]) -> Vec<u8> {
    digest(&SHA256, bytes).as_ref().to_vec()
}

fn cbor(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    ciborium::ser::into_writer(value, &mut out).expect("cbor");
    out
}

fn text(value: &str) -> Value {
    Value::Text(value.into())
}

pub struct FakeApple {
    pub root_der: Vec<u8>,
    intermediate_der: Vec<u8>,
    intermediate: Issuer<'static, KeyPair>,
}

/// How a device's attestation should be made; every field can be broken.
pub struct AttestationShape<'a> {
    pub app_id: &'a str,
    pub aaguid: &'a [u8; 16],
    pub counter: u32,
    pub challenge_seen: &'a [u8],
    pub expired: bool,
}

pub struct FakeDevice {
    pub key_id: Vec<u8>,
    key: EcdsaKeyPair,
    pub counter: u32,
    pub app_id: String,
}

impl FakeApple {
    pub fn new() -> Self {
        let root_key = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).expect("root key");
        let mut root_params = CertificateParams::new(Vec::<String>::new()).expect("params");
        root_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let root = root_params.self_signed(&root_key).expect("root");
        let root_issuer = Issuer::new(root_params, root_key);

        let intermediate_key = KeyPair::generate_for(&PKCS_ECDSA_P384_SHA384).expect("key");
        let mut intermediate_params = CertificateParams::new(Vec::<String>::new()).expect("params");
        intermediate_params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        let intermediate = intermediate_params
            .signed_by(&intermediate_key, &root_issuer)
            .expect("intermediate");
        Self {
            root_der: root.der().to_vec(),
            intermediate_der: intermediate.der().to_vec(),
            intermediate: Issuer::new(intermediate_params, intermediate_key),
        }
    }

    /// A device key attested as `shape` says; returns the device and the
    /// attestation object.
    pub fn attest(&self, shape: &AttestationShape<'_>) -> (FakeDevice, Vec<u8>) {
        let rng = SystemRandom::new();
        let pkcs8 =
            EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &rng).expect("pkcs8");
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref(), &rng)
            .expect("key");
        let public_key = key.public_key().as_ref().to_vec();
        let key_id = sha256(&public_key);

        let mut auth_data = sha256(shape.app_id.as_bytes());
        auth_data.push(0x41);
        auth_data.extend_from_slice(&shape.counter.to_be_bytes());
        auth_data.extend_from_slice(shape.aaguid);
        auth_data.extend_from_slice(&(key_id.len() as u16).to_be_bytes());
        auth_data.extend_from_slice(&key_id);
        auth_data.extend_from_slice(&[0xa5, 0x01, 0x02]); // COSE key, not read by the server

        let mut signed = auth_data.clone();
        signed.extend_from_slice(&sha256(shape.challenge_seen));
        let nonce = sha256(&signed);
        let mut extension = vec![0x30, 0x24, 0xa1, 0x22, 0x04, 0x20];
        extension.extend_from_slice(&nonce);

        let leaf_key = KeyPair::try_from(pkcs8.as_ref()).expect("rcgen key");
        let mut params = CertificateParams::new(Vec::<String>::new()).expect("params");
        params
            .custom_extensions
            .push(CustomExtension::from_oid_content(
                &[1, 2, 840, 113635, 100, 8, 2],
                extension,
            ));
        if shape.expired {
            params.not_before = date_time_ymd(2020, 1, 1);
            params.not_after = date_time_ymd(2021, 1, 1);
        }
        let leaf = params
            .signed_by(&leaf_key, &self.intermediate)
            .expect("leaf");

        let object = Value::Map(vec![
            (text("fmt"), text("apple-appattest")),
            (
                text("attStmt"),
                Value::Map(vec![
                    (
                        text("x5c"),
                        Value::Array(vec![
                            Value::Bytes(leaf.der().to_vec()),
                            Value::Bytes(self.intermediate_der.clone()),
                        ]),
                    ),
                    (text("receipt"), Value::Bytes(vec![1, 2, 3])),
                ]),
            ),
            (text("authData"), Value::Bytes(auth_data)),
        ]);
        let device = FakeDevice {
            key_id,
            key,
            counter: 0,
            app_id: shape.app_id.to_string(),
        };
        (device, cbor(&object))
    }

    /// A well-formed production attestation over `challenge`.
    pub fn attest_ok(&self, challenge: &[u8]) -> (FakeDevice, Vec<u8>) {
        self.attest(&AttestationShape {
            app_id: APP_ID,
            aaguid: PRODUCTION,
            counter: 0,
            challenge_seen: challenge,
            expired: false,
        })
    }
}

impl FakeDevice {
    /// `generateAssertion`: the next counter, signed over `client_data_hash`.
    pub fn assert(&mut self, client_data_hash: &[u8]) -> Vec<u8> {
        self.counter += 1;
        self.assertion_with_counter(client_data_hash, self.counter)
    }

    pub fn assertion_with_counter(&self, client_data_hash: &[u8], counter: u32) -> Vec<u8> {
        let mut auth_data = sha256(self.app_id.as_bytes());
        auth_data.push(0x40);
        auth_data.extend_from_slice(&counter.to_be_bytes());
        let mut signed = auth_data.clone();
        signed.extend_from_slice(client_data_hash);
        let nonce = sha256(&signed);
        let signature = self.key.sign(&SystemRandom::new(), &nonce).expect("sign");
        cbor(&Value::Map(vec![
            (text("signature"), Value::Bytes(signature.as_ref().to_vec())),
            (text("authenticatorData"), Value::Bytes(auth_data)),
        ]))
    }
}
