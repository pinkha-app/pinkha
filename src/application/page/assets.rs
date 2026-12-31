//! The images of a page: read by their bytes, named by their content.

use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use publish_api::AssetKind;

use crate::domain::place::percent_encode;

use super::{Asset, ImageSource, Medium, PAPER_PICTURES, RenderError};

/// The format the bytes say, never the extension: a `.png` can hold an SVG.
pub fn sniff(bytes: &[u8]) -> Result<AssetKind, &'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Ok(AssetKind::Jpeg);
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok(AssetKind::Png);
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Ok(AssetKind::Gif);
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Ok(AssetKind::Webp);
    }
    Err(describe_refused(bytes))
}

/// A name for what was refused, so the app can say why.
fn describe_refused(bytes: &[u8]) -> &'static str {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).to_ascii_lowercase();
    if head.contains("<svg") || head.trim_start().starts_with("<?xml") {
        return "svg";
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        let brand = &bytes[8..12];
        if [b"heic", b"heix", b"mif1", b"msf1", b"hevc"]
            .iter()
            .any(|b| brand == *b)
        {
            return "heic";
        }
        if brand == b"avif" {
            return "avif";
        }
        return "video";
    }
    if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        return "tiff";
    }
    if bytes.starts_with(b"BM") {
        return "bmp";
    }
    if bytes.starts_with(b"%PDF") {
        return "pdf";
    }
    if bytes.is_empty() {
        return "empty";
    }
    "unknown"
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// The images a render has met so far, by published name: one asset per
/// distinct content, however many blocks show it.
pub struct AssetCollector<'a> {
    source: &'a dyn ImageSource,
    page_id: &'a str,
    by_name: BTreeMap<String, Asset>,
    medium: Medium,
}

impl<'a> AssetCollector<'a> {
    pub fn new(source: &'a dyn ImageSource, page_id: &'a str, medium: Medium) -> Self {
        Self {
            source,
            page_id,
            medium,
            by_name: BTreeMap::new(),
        }
    }

    /// The `src` of the image a leaf calls `file`: `/<page id>/<name>`.
    pub fn add(&mut self, file: &str) -> Result<String, RenderError> {
        if self.medium == Medium::Paper {
            return Ok(format!("{PAPER_PICTURES}{}", percent_encode(file)));
        }
        let bytes = self
            .source
            .image(file)
            .ok_or_else(|| RenderError::MissingImage {
                file: file.to_string(),
            })?;
        self.add_bytes(file, bytes)
    }

    /// The same for a picture made for the page. `file` names it in an error.
    pub fn add_bytes(&mut self, file: &str, bytes: Vec<u8>) -> Result<String, RenderError> {
        let kind = sniff(&bytes).map_err(|format| RenderError::UnsupportedImage {
            file: file.to_string(),
            format: format.to_string(),
        })?;
        if self.medium == Medium::Paper {
            let data = STANDARD.encode(&bytes);
            return Ok(format!("data:{};base64,{data}", kind.content_type()));
        }
        let sha256 = sha256_hex(&bytes);
        let name = format!("{sha256}.{}", kind.extension());
        let src = format!("/{}/{name}", self.page_id);
        self.by_name.entry(name.clone()).or_insert_with(|| Asset {
            name,
            content_type: kind.content_type(),
            kind,
            sha256,
            bytes,
        });
        Ok(src)
    }

    /// Sorted by name: the order cannot depend on the order of the blocks.
    pub fn finish(self) -> Vec<Asset> {
        self.by_name.into_values().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_are_read_from_the_bytes() {
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Ok(AssetKind::Jpeg));
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n...."), Ok(AssetKind::Png));
        assert_eq!(sniff(b"GIF89a.."), Ok(AssetKind::Gif));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 "), Ok(AssetKind::Webp));
        assert_eq!(
            sniff(b"<svg xmlns='http://www.w3.org/2000/svg'/>"),
            Err("svg")
        );
        assert_eq!(sniff(b"<?xml version='1.0'?><svg/>"), Err("svg"));
        assert_eq!(sniff(b"\0\0\0\x18ftypheic\0\0\0\0"), Err("heic"));
        assert_eq!(sniff(b"\0\0\0\x18ftypavif\0\0\0\0"), Err("avif"));
        assert_eq!(sniff(b"\0\0\0\x18ftypisom\0\0\0\0"), Err("video"));
        assert_eq!(sniff(b"II*\0...."), Err("tiff"));
        assert_eq!(sniff(b"BM......"), Err("bmp"));
        assert_eq!(sniff(b"%PDF-1.7"), Err("pdf"));
        assert_eq!(sniff(b""), Err("empty"));
        assert_eq!(sniff(b"hello"), Err("unknown"));
    }

    #[test]
    fn the_digest_is_lowercase_hex_sha256() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
