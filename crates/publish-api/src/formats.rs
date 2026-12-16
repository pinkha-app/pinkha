/// A page id: 16 random bytes in lowercase base32 without padding.
pub const PAGE_ID_LEN: usize = 26;
/// Every capability token starts with this, so secret scanners can spot one.
pub const TOKEN_PREFIX: &str = "pkp_";
/// `pkp_` + 32 random bytes in base64url without padding.
pub const TOKEN_LEN: usize = TOKEN_PREFIX.len() + 43;

pub fn is_page_id(value: &str) -> bool {
    value.len() == PAGE_ID_LEN
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
}

pub fn is_token(value: &str) -> bool {
    value.len() == TOKEN_LEN
        && value.strip_prefix(TOKEN_PREFIX).is_some_and(|rest| {
            rest.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

/// The image formats a page may carry. No SVG: an SVG document can hold script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetKind {
    Jpeg,
    Png,
    Gif,
    Webp,
}

impl AssetKind {
    pub fn from_extension(extension: &str) -> Option<Self> {
        match extension {
            "jpg" => Some(Self::Jpeg),
            "png" => Some(Self::Png),
            "gif" => Some(Self::Gif),
            "webp" => Some(Self::Webp),
            _ => None,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Gif => "gif",
            Self::Webp => "webp",
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_ids_are_26_base32_characters() {
        assert!(is_page_id("k3v7q2mzx4a6ndt5ry2hwe7bpu"));
        assert!(!is_page_id("k3v7q2mzx4a6ndt5ry2hwe7bp"));
        assert!(!is_page_id("K3V7Q2MZX4A6NDT5RY2HWE7BPU"));
        assert!(!is_page_id("k3v7q2mzx4a6ndt5ry2hwe7bp1"));
        assert!(!is_page_id("../../../../../../etc/pass"));
    }

    #[test]
    fn tokens_carry_their_prefix_and_43_base64url_characters() {
        let body = "A".repeat(42) + "_";
        assert!(is_token(&format!("pkp_{body}")));
        assert!(!is_token(&format!("pkx_{body}")));
        assert!(!is_token(&format!("pkp_{}", &body[1..])));
        assert!(!is_token(&format!("pkp_{}+", &body[1..])));
    }

    #[test]
    fn only_raster_formats_are_admitted() {
        for kind in [
            AssetKind::Jpeg,
            AssetKind::Png,
            AssetKind::Gif,
            AssetKind::Webp,
        ] {
            assert_eq!(AssetKind::from_extension(kind.extension()), Some(kind));
        }
        assert_eq!(AssetKind::from_extension("svg"), None);
        assert_eq!(AssetKind::from_extension("heic"), None);
        assert_eq!(AssetKind::from_extension("JPG"), None);
    }
}
