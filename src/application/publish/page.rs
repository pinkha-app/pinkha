//! A rendered page and the manifest that describes it to the server.

use publish_api::{AssetEntry, AssetKind, HtmlEntry, Manifest};
use ring::digest::{SHA256, digest};

/// Lowercase hex SHA-256, the contract's digest format.
pub fn sha256_hex(bytes: &[u8]) -> String {
    digest(&SHA256, bytes)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// One image of a page, named by its content: `<sha256>.<ext>`. Its name
/// changes exactly when its bytes do, so an unchanged image is never sent
/// twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageAsset {
    pub name: String,
    pub bytes: Vec<u8>,
}

impl PageAsset {
    pub fn new(bytes: Vec<u8>, kind: AssetKind) -> Self {
        Self {
            name: format!("{}.{}", sha256_hex(&bytes), kind.extension()),
            bytes,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RenderedPage {
    pub html: Vec<u8>,
    assets: Vec<PageAsset>,
}

impl RenderedPage {
    pub fn new(html: Vec<u8>) -> Self {
        Self {
            html,
            assets: Vec::new(),
        }
    }

    /// Adds an image; the same image used twice is kept once. Returns its
    /// name, for the `src` the HTML gives it.
    pub fn add_asset(&mut self, asset: PageAsset) -> String {
        let name = asset.name.clone();
        if !self.assets.iter().any(|known| known.name == name) {
            self.assets.push(asset);
        }
        name
    }

    pub fn assets(&self) -> &[PageAsset] {
        &self.assets
    }

    pub fn manifest(&self) -> Manifest {
        Manifest {
            html: HtmlEntry {
                sha256: sha256_hex(&self.html),
                size: self.html.len() as u64,
            },
            assets: self
                .assets
                .iter()
                .map(|asset| AssetEntry {
                    name: asset.name.clone(),
                    sha256: sha256_hex(&asset.bytes),
                    size: asset.bytes.len() as u64,
                })
                .collect(),
        }
    }

    /// The bytes an upload `key` designates: `<page id>` is the HTML,
    /// `<page id>/<name>` an image.
    pub fn bytes_for_key(&self, page_id: &str, key: &str) -> Option<&[u8]> {
        if key == page_id {
            return Some(&self.html);
        }
        let name = key.strip_prefix(page_id)?.strip_prefix('/')?;
        self.assets
            .iter()
            .find(|asset| asset.name == name)
            .map(|asset| asset.bytes.as_slice())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use publish_api::Limits;

    #[test]
    fn an_image_is_named_by_its_digest_and_kept_once() {
        let mut page = RenderedPage::new(b"<p>hi</p>".to_vec());
        let first = page.add_asset(PageAsset::new(b"png bytes".to_vec(), AssetKind::Png));
        let again = page.add_asset(PageAsset::new(b"png bytes".to_vec(), AssetKind::Png));
        assert_eq!(first, again);
        assert_eq!(first, format!("{}.png", sha256_hex(b"png bytes")));
        assert_eq!(page.assets().len(), 1);
        assert_eq!(page.manifest().validate(&Limits::default()), Ok(()));
    }

    #[test]
    fn upload_keys_resolve_to_their_bytes() {
        let mut page = RenderedPage::new(b"html".to_vec());
        let name = page.add_asset(PageAsset::new(b"gif".to_vec(), AssetKind::Gif));
        assert_eq!(page.bytes_for_key("abc", "abc"), Some(&b"html"[..]));
        assert_eq!(
            page.bytes_for_key("abc", &format!("abc/{name}")),
            Some(&b"gif"[..])
        );
        assert_eq!(page.bytes_for_key("abc", "abc/unknown.gif"), None);
        assert_eq!(page.bytes_for_key("abc", "other/x"), None);
        assert_eq!(page.bytes_for_key("abc", &format!("abc{name}")), None);
    }

    #[test]
    fn the_manifest_describes_the_bytes() {
        let page = RenderedPage::new(b"hello".to_vec());
        let manifest = page.manifest();
        assert_eq!(manifest.html.size, 5);
        assert_eq!(
            manifest.html.sha256,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert!(manifest.assets.is_empty());
    }
}
