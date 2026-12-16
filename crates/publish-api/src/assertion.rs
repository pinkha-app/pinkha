use ring::digest::{SHA256, digest};

/// The bytes an App Attest assertion signs for one request:
/// `"{METHOD}\n{path}\n{hex sha256 of the body}"`.
///
/// Binding method, path and body means an assertion cannot be replayed on
/// another request; Apple's counter, checked by the server, stops a replay of
/// the same one. `path` has no host and no query string.
pub fn client_data(method: &str, path: &str, body: &[u8]) -> String {
    format!(
        "{}\n{}\n{}",
        method.to_ascii_uppercase(),
        path,
        hex(digest(&SHA256, body).as_ref())
    )
}

/// `SHA256(client_data(…))`: the `clientDataHash` given to
/// `DCAppAttestService.generateAssertion`.
pub fn client_data_hash(method: &str, path: &str, body: &[u8]) -> [u8; 32] {
    let mut hash = [0u8; 32];
    hash.copy_from_slice(digest(&SHA256, client_data(method, path, body).as_bytes()).as_ref());
    hash
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[usize::from(byte >> 4)] as char);
        out.push(DIGITS[usize::from(byte & 0x0f)] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    #[test]
    fn an_empty_body_hashes_to_the_sha256_of_nothing() {
        assert_eq!(
            client_data("post", "/pages", b""),
            format!("POST\n/pages\n{EMPTY_SHA256}")
        );
    }

    #[test]
    fn the_hash_changes_with_method_path_and_body() {
        let base = client_data_hash("PUT", "/pages/a", b"{}");
        assert_ne!(base, client_data_hash("POST", "/pages/a", b"{}"));
        assert_ne!(base, client_data_hash("PUT", "/pages/b", b"{}"));
        assert_ne!(base, client_data_hash("PUT", "/pages/a", b"{ }"));
        assert_eq!(base, client_data_hash("put", "/pages/a", b"{}"));
    }

    #[test]
    fn hex_is_lowercase_and_two_digits_per_byte() {
        assert_eq!(hex(&[0x00, 0x0f, 0xa0, 0xff]), "000fa0ff");
    }
}
