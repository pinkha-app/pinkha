//! A leaf rendered, then laid out on disk the way S3 serves it: the images at
//! `<page id>/<sha256>.<ext>`. The HTML, which S3 keeps under the key
//! `<page id>`, is written as `<page id>.html`: a folder cannot share a name
//! with a file on disk.
//!
//! Set `PINKHA_PAGE_OUT=<folder>` to keep the result and open it in a browser
//! (`utilities/docs/PAGES.md`, « Voir une page »).

mod page_support;
mod vault_support;

use std::path::PathBuf;

use pinkha::application::page::{Language, PageResources, render_page, sniff_image};
use pinkha::domain::leaf::{Block, BlockContent};
use uuid::Uuid;

use page_support::{OTHER_PAGE_URL, PAGE_ID, audit, gradient_png};
use vault_support::SampleVault;
use vault_support::zones::PARIS;

fn sha256_hex(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn images(blocks: &[Block], out: &mut Vec<String>) {
    for b in blocks {
        if let BlockContent::Image { file, .. } = &b.content {
            out.push(file.clone());
        }
        images(&b.children, out);
    }
}

#[test]
fn a_sample_leaf_is_published_to_disk_and_reads_back_intact() {
    let vault = SampleVault::load();
    let leaf = vault.parse("Tous les blocs.md", &PARIS).leaf;

    let mut resources = PageResources::default();
    let mut files = Vec::new();
    images(&leaf.blocks, &mut files);
    files.push(leaf.cover.clone().expect("the sample has a cover"));
    for file in files {
        resources
            .images
            .insert(file, gradient_png(640, 240, [224, 173, 126], [92, 50, 26]));
    }
    for file in &vault.files {
        resources.titles.insert(file.id, file.stem.clone());
    }
    resources.pages.insert(
        vault.file("Tous les blocs/Une sous-page.md").id,
        OTHER_PAGE_URL.into(),
    );
    resources
        .passages
        .insert(vault_support::VERSE_REFERENCE.into(), vault.passage.clone());

    let context = resources.context(PAGE_ID, Language::French, Some("Carnet d’essai"));
    let page = render_page(&leaf, &context).expect("renders");
    audit(&page.html, PAGE_ID).unwrap_or_else(|e| panic!("{e}"));
    // The sample shows the same picture as its cover and in an image block.
    assert_eq!(page.assets.len(), 1, "one asset per distinct picture");

    let root: PathBuf = std::env::var_os("PINKHA_PAGE_OUT").map_or_else(
        || std::env::temp_dir().join(format!("pinkha-page-{}", Uuid::new_v4())),
        PathBuf::from,
    );
    let assets_dir = root.join(PAGE_ID);
    std::fs::create_dir_all(&assets_dir).expect("folders");
    std::fs::write(root.join(format!("{PAGE_ID}.html")), &page.html).expect("page.html");
    for asset in &page.assets {
        std::fs::write(assets_dir.join(&asset.name), &asset.bytes).expect("asset");
    }

    // What a reader would fetch matches what the manifest announced.
    let html = std::fs::read(root.join(format!("{PAGE_ID}.html"))).expect("read page");
    assert_eq!(sha256_hex(&html), page.manifest.html.sha256);
    assert_eq!(html.len() as u64, page.manifest.html.size);
    for entry in &page.manifest.assets {
        let bytes = std::fs::read(assets_dir.join(&entry.name)).expect("read asset");
        assert_eq!(sha256_hex(&bytes), entry.sha256);
        assert_eq!(bytes.len() as u64, entry.size);
        let kind = sniff_image(&bytes).expect("an image format pages carry");
        assert!(entry.name.ends_with(&format!(".{}", kind.extension())));
        let src = format!("src=\"/{PAGE_ID}/{}\"", entry.name);
        assert!(String::from_utf8_lossy(&html).contains(&src), "{src}");
    }

    // A second render of the unchanged leaf would upload nothing.
    let again = render_page(&leaf, &context).expect("renders again");
    assert_eq!(again.manifest, page.manifest);

    // The sample is in Tranquille, dark in both schemes: two more themes, to
    // look at a light scheme and a tinted one too.
    if std::env::var_os("PINKHA_PAGE_OUT").is_some() {
        for theme in ["original", "calme"] {
            let mut variant = leaf.clone();
            variant.theme = Some(theme.into());
            let page = render_page(&variant, &context).expect("variant");
            std::fs::write(root.join(format!("{theme}.html")), &page.html).expect("variant page");
        }
    }

    if std::env::var_os("PINKHA_PAGE_OUT").is_none() {
        std::fs::remove_dir_all(&root).expect("clean up");
    }
}
