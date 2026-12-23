use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::formats::AssetKind;
use crate::limits::Limits;

/// The body of `PUT /pages/{id}`: the whole page, which replaces the previous
/// manifest. The bytes go to S3 afterwards, through presigned URLs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub html: HtmlEntry,
    pub assets: Vec<AssetEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HtmlEntry {
    /// Lowercase hex SHA-256 of the HTML bytes.
    pub sha256: String,
    /// Size in bytes.
    pub size: u64,
}

/// One image. Its content type is not sent: it follows from the extension,
/// so the two can never disagree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetEntry {
    /// `<sha256>.<ext>`, the name it is served under: `/<page id>/<name>`.
    pub name: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestError {
    BadDigest { what: String },
    BadAssetName { name: String },
    UnsupportedType { name: String },
    DuplicateAsset { name: String },
    HtmlTooLarge { size: u64, max: u64 },
    AssetTooLarge { name: String, size: u64, max: u64 },
    TooManyAssets { count: usize, max: usize },
    PageTooLarge { size: u64, max: u64 },
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadDigest { what } => write!(f, "{what}: sha256 must be 64 lowercase hex digits"),
            Self::BadAssetName { name } => {
                write!(f, "{name}: an image is named <its sha256>.<extension>")
            }
            Self::UnsupportedType { name } => {
                write!(
                    f,
                    "{name}: only jpg, png, gif and webp images are published"
                )
            }
            Self::DuplicateAsset { name } => write!(f, "{name} is listed twice"),
            Self::HtmlTooLarge { size, max } => write!(f, "HTML is {size} bytes, limit {max}"),
            Self::AssetTooLarge { name, size, max } => {
                write!(f, "{name} is {size} bytes, limit {max}")
            }
            Self::TooManyAssets { count, max } => write!(f, "{count} images, limit {max}"),
            Self::PageTooLarge { size, max } => write!(f, "page is {size} bytes, limit {max}"),
        }
    }
}

impl std::error::Error for ManifestError {}

impl ManifestError {
    /// The error code the server answers with for this failure.
    pub fn code(&self) -> crate::ErrorCode {
        use crate::ErrorCode;
        match self {
            Self::BadDigest { .. } | Self::BadAssetName { .. } | Self::DuplicateAsset { .. } => {
                ErrorCode::PayloadInvalid
            }
            Self::UnsupportedType { .. } => ErrorCode::UnsupportedType,
            Self::HtmlTooLarge { .. }
            | Self::AssetTooLarge { .. }
            | Self::TooManyAssets { .. }
            | Self::PageTooLarge { .. } => ErrorCode::TooLarge,
        }
    }
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl AssetEntry {
    /// The image format, read from the name, once the name is known valid.
    pub fn kind(&self) -> Option<AssetKind> {
        let (_, extension) = self.name.split_once('.')?;
        AssetKind::from_extension(extension)
    }
}

impl Manifest {
    /// Total bytes the page stores: HTML plus every image.
    pub fn total_size(&self) -> u64 {
        self.assets
            .iter()
            .fold(self.html.size, |sum, asset| sum.saturating_add(asset.size))
    }

    /// Checks shape and limits. The server runs it on every `PUT`; the app can
    /// run it before asking, to name the limit to the user.
    pub fn validate(&self, limits: &Limits) -> Result<(), ManifestError> {
        if !is_sha256_hex(&self.html.sha256) {
            return Err(ManifestError::BadDigest {
                what: "html".into(),
            });
        }
        if self.html.size > limits.max_html_bytes {
            return Err(ManifestError::HtmlTooLarge {
                size: self.html.size,
                max: limits.max_html_bytes,
            });
        }
        if self.assets.len() > limits.max_assets {
            return Err(ManifestError::TooManyAssets {
                count: self.assets.len(),
                max: limits.max_assets,
            });
        }
        let mut seen = HashSet::new();
        for asset in &self.assets {
            if !is_sha256_hex(&asset.sha256) {
                return Err(ManifestError::BadDigest {
                    what: asset.name.clone(),
                });
            }
            let Some((stem, extension)) = asset.name.split_once('.') else {
                return Err(ManifestError::BadAssetName {
                    name: asset.name.clone(),
                });
            };
            if stem != asset.sha256 {
                return Err(ManifestError::BadAssetName {
                    name: asset.name.clone(),
                });
            }
            if AssetKind::from_extension(extension).is_none() {
                return Err(ManifestError::UnsupportedType {
                    name: asset.name.clone(),
                });
            }
            if !seen.insert(asset.name.as_str()) {
                return Err(ManifestError::DuplicateAsset {
                    name: asset.name.clone(),
                });
            }
            if asset.size > limits.max_asset_bytes {
                return Err(ManifestError::AssetTooLarge {
                    name: asset.name.clone(),
                    size: asset.size,
                    max: limits.max_asset_bytes,
                });
            }
        }
        let total = self.total_size();
        if total > limits.max_page_bytes {
            return Err(ManifestError::PageTooLarge {
                size: total,
                max: limits.max_page_bytes,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha(fill: char) -> String {
        std::iter::repeat_n(fill, 64).collect()
    }

    fn asset(fill: char, ext: &str, size: u64) -> AssetEntry {
        AssetEntry {
            name: format!("{}.{ext}", sha(fill)),
            sha256: sha(fill),
            size,
        }
    }

    fn manifest(assets: Vec<AssetEntry>) -> Manifest {
        Manifest {
            html: HtmlEntry {
                sha256: sha('0'),
                size: 1000,
            },
            assets,
        }
    }

    #[test]
    fn a_page_with_images_passes() {
        let page = manifest(vec![asset('a', "jpg", 10), asset('b', "webp", 20)]);
        assert_eq!(page.validate(&Limits::default()), Ok(()));
        assert_eq!(page.total_size(), 1030);
        assert_eq!(page.assets[1].kind(), Some(AssetKind::Webp));
    }

    #[test]
    fn an_image_name_must_be_its_digest() {
        let mut wrong = asset('a', "jpg", 10);
        wrong.name = format!("{}.jpg", sha('b'));
        let error = manifest(vec![wrong]).validate(&Limits::default());
        assert!(matches!(error, Err(ManifestError::BadAssetName { .. })));
    }

    #[test]
    fn svg_and_heic_are_refused_as_unsupported() {
        for ext in ["svg", "heic"] {
            let error = manifest(vec![asset('a', ext, 10)]).validate(&Limits::default());
            assert_eq!(
                error.map_err(|e| e.code()),
                Err(crate::ErrorCode::UnsupportedType)
            );
        }
    }

    #[test]
    fn a_duplicate_image_is_refused() {
        let error =
            manifest(vec![asset('a', "png", 1), asset('a', "png", 1)]).validate(&Limits::default());
        assert!(matches!(error, Err(ManifestError::DuplicateAsset { .. })));
    }

    #[test]
    fn uppercase_digests_are_refused() {
        let mut page = manifest(vec![]);
        page.html.sha256 = sha('A');
        assert!(matches!(
            page.validate(&Limits::default()),
            Err(ManifestError::BadDigest { .. })
        ));
    }

    #[test]
    fn each_limit_is_named() {
        let limits = Limits {
            max_html_bytes: 999,
            ..Limits::default()
        };
        assert!(matches!(
            manifest(vec![]).validate(&limits),
            Err(ManifestError::HtmlTooLarge {
                size: 1000,
                max: 999
            })
        ));

        let limits = Limits {
            max_asset_bytes: 5,
            ..Limits::default()
        };
        assert!(matches!(
            manifest(vec![asset('a', "gif", 6)]).validate(&limits),
            Err(ManifestError::AssetTooLarge { .. })
        ));

        let limits = Limits {
            max_assets: 1,
            ..Limits::default()
        };
        assert!(matches!(
            manifest(vec![asset('a', "gif", 1), asset('b', "gif", 1)]).validate(&limits),
            Err(ManifestError::TooManyAssets { count: 2, max: 1 })
        ));

        let limits = Limits {
            max_page_bytes: 1005,
            ..Limits::default()
        };
        assert_eq!(
            manifest(vec![asset('a', "gif", 3), asset('b', "gif", 3)])
                .validate(&limits)
                .map_err(|e| e.code()),
            Err(crate::ErrorCode::TooLarge)
        );
    }

    #[test]
    fn the_wire_shape_is_the_documented_one() {
        let page = manifest(vec![asset('a', "jpg", 10)]);
        let json = serde_json::to_value(&page).expect("serializes");
        assert_eq!(json["html"]["size"], 1000);
        assert_eq!(json["assets"][0]["name"], format!("{}.jpg", sha('a')));
        let unknown = r#"{"html":{"sha256":"x","size":1},"assets":[],"extra":1}"#;
        assert!(serde_json::from_str::<Manifest>(unknown).is_err());
    }
}
