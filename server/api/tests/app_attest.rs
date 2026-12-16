//! The production App Attest verifier against a fake Apple of the same shape.

mod support;

use pinkha_api::application::ports::AttestVerifier;
use pinkha_api::infrastructure::app_attest::{
    APPLE_ROOT_PEM, AppleAppAttest, Environment, pem_to_der,
};
use support::{APP_ID, AttestationShape, DEVELOPMENT, FakeApple, PRODUCTION, sha256};

const NOW: i64 = 1_797_400_000; // 2026-12-16

fn verifier(apple: &FakeApple, environment: Environment) -> AppleAppAttest {
    AppleAppAttest::new(apple.root_der.clone(), APP_ID, environment)
}

fn shape<'a>(challenge: &'a [u8]) -> AttestationShape<'a> {
    AttestationShape {
        app_id: APP_ID,
        aaguid: PRODUCTION,
        counter: 0,
        challenge_seen: challenge,
        expired: false,
    }
}

#[test]
fn a_genuine_attestation_yields_the_public_key() {
    let apple = FakeApple::new();
    let (device, attestation) = apple.attest_ok(b"challenge");
    let key = verifier(&apple, Environment::Production)
        .verify_attestation(&attestation, b"challenge", &device.key_id, NOW)
        .expect("valid");
    assert_eq!(key.len(), 65);
    assert_eq!(sha256(&key), device.key_id);
}

#[test]
fn another_challenge_is_refused() {
    let apple = FakeApple::new();
    let (device, attestation) = apple.attest_ok(b"challenge");
    let result = verifier(&apple, Environment::Production).verify_attestation(
        &attestation,
        b"other",
        &device.key_id,
        NOW,
    );
    assert!(result.is_err());
}

#[test]
fn a_chain_from_another_root_is_refused() {
    let apple = FakeApple::new();
    let impostor = FakeApple::new();
    let (device, attestation) = impostor.attest_ok(b"c");
    let result = verifier(&apple, Environment::Production).verify_attestation(
        &attestation,
        b"c",
        &device.key_id,
        NOW,
    );
    assert!(result.is_err());
}

#[test]
fn another_app_another_counter_or_environment_is_refused() {
    let apple = FakeApple::new();
    let production = verifier(&apple, Environment::Production);
    let cases = [
        AttestationShape {
            app_id: "N49VNC2G57.com.example.other",
            ..shape(b"c")
        },
        AttestationShape {
            counter: 1,
            ..shape(b"c")
        },
        AttestationShape {
            aaguid: DEVELOPMENT,
            ..shape(b"c")
        },
        AttestationShape {
            expired: true,
            ..shape(b"c")
        },
    ];
    for case in &cases {
        let (device, attestation) = apple.attest(case);
        assert!(
            production
                .verify_attestation(&attestation, b"c", &device.key_id, NOW)
                .is_err()
        );
    }
}

#[test]
fn development_accepts_only_development() {
    let apple = FakeApple::new();
    let development = verifier(&apple, Environment::Development);
    let (device, attestation) = apple.attest(&AttestationShape {
        aaguid: DEVELOPMENT,
        ..shape(b"c")
    });
    assert!(
        development
            .verify_attestation(&attestation, b"c", &device.key_id, NOW)
            .is_ok()
    );
    let (device, attestation) = apple.attest_ok(b"c");
    assert!(
        development
            .verify_attestation(&attestation, b"c", &device.key_id, NOW)
            .is_err()
    );
}

#[test]
fn a_key_id_that_is_not_the_key_is_refused() {
    let apple = FakeApple::new();
    let (_, attestation) = apple.attest_ok(b"c");
    let result = verifier(&apple, Environment::Production).verify_attestation(
        &attestation,
        b"c",
        &[0u8; 32],
        NOW,
    );
    assert!(result.is_err());
}

#[test]
fn garbage_is_refused_without_panicking() {
    let apple = FakeApple::new();
    let v = verifier(&apple, Environment::Production);
    assert!(v.verify_attestation(b"", b"c", &[0; 32], NOW).is_err());
    assert!(v.verify_attestation(&[0xa0], b"c", &[0; 32], NOW).is_err());
    assert!(v.verify_assertion(b"\xff\x00", &[0; 32], &[4; 65]).is_err());
}

#[test]
fn assertions_return_their_counter_and_bind_the_request() {
    let apple = FakeApple::new();
    let (mut device, attestation) = apple.attest_ok(b"c");
    let v = verifier(&apple, Environment::Production);
    let key = v
        .verify_attestation(&attestation, b"c", &device.key_id, NOW)
        .expect("valid");

    let hash = sha256(b"request");
    let assertion = device.assert(&hash);
    let mut hash32 = [0u8; 32];
    hash32.copy_from_slice(&hash);
    assert_eq!(v.verify_assertion(&assertion, &hash32, &key), Ok(1));

    let other: [u8; 32] = [9; 32];
    assert!(v.verify_assertion(&assertion, &other, &key).is_err());
}

#[test]
fn apples_bundled_root_is_the_published_one() {
    let der = pem_to_der(APPLE_ROOT_PEM).expect("pem");
    let fingerprint: String = sha256(&der).iter().map(|b| format!("{b:02X}")).collect();
    assert_eq!(
        fingerprint,
        "1CB9823BA28BA6AD2D33A006941DE2AE4F513EF1D4E831B9F7E0FA7B6242C932"
    );
    assert!(AppleAppAttest::pinkha(Environment::Production).is_ok());
}
