use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use publish_api::TOKEN_PREFIX;
use ring::digest::{SHA256, digest};

const BASE32: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// 16 random bytes → 26 lowercase base32 characters (RFC 4648, no padding).
pub fn page_id_from(bytes: [u8; 16]) -> String {
    let mut out = String::with_capacity(publish_api::PAGE_ID_LEN);
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for byte in bytes {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(BASE32[((buffer >> bits) & 0x1f) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(BASE32[((buffer << (5 - bits)) & 0x1f) as usize] as char);
    }
    out
}

/// 32 random bytes → `pkp_` + 43 base64url characters.
pub fn token_from(bytes: [u8; 32]) -> String {
    format!("{TOKEN_PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes))
}

/// What the server keeps of a token: its SHA-256, in hex.
pub fn token_digest(token: &str) -> String {
    hex(digest(&SHA256, token.as_bytes()).as_ref())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(digest(&SHA256, bytes).as_ref())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Decodes lowercase or uppercase hex; `None` on any other character.
pub fn unhex(value: &str) -> Option<Vec<u8>> {
    if !value.len().is_multiple_of(2) {
        return None;
    }
    (0..value.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(value.get(i..i + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_ids_satisfy_the_contract() {
        for fill in [0u8, 0x5a, 0xff] {
            let id = page_id_from([fill; 16]);
            assert!(publish_api::is_page_id(&id), "{id}");
        }
        // RFC 4648 test vector, "foobar" → MZXW6YTBOI (lowercased).
        let mut bytes = [0u8; 16];
        bytes[..6].copy_from_slice(b"foobar");
        assert!(page_id_from(bytes).starts_with("mzxw6ytboi"));
    }

    #[test]
    fn tokens_satisfy_the_contract_and_are_never_kept_in_clear() {
        let token = token_from([7; 32]);
        assert!(publish_api::is_token(&token));
        let kept = token_digest(&token);
        assert_eq!(kept.len(), 64);
        assert!(!kept.contains(&token[4..]));
    }

    #[test]
    fn hex_round_trips() {
        assert_eq!(
            unhex(&hex(&[0, 1, 0xab, 0xff])),
            Some(vec![0, 1, 0xab, 0xff])
        );
        assert_eq!(unhex("abc"), None);
        assert_eq!(unhex("zz"), None);
    }
}
