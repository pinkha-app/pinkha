//! A leaf as a published web page (phase 5, `PINKHA-CLOUD.md` § 6 and
//! `PUBLISH-API.md` § 6). The rules are written out in `utilities/docs/PAGES.md`.
//!
//! A pure function: no file is opened, nothing goes on the network. What the
//! leaf alone does not know — the bytes of its images, which linked leaves
//! are published and where, the verse cache, the language — comes in a
//! [`PageContext`].
//!
//! ```text
//!   Leaf ──► render_page ──► RenderedPage { html, assets, manifest }
//!              ▲                    │            │          │
//!   PageContext┘                    │            │          └► PUT /pages/{id}
//!   (page id, images, links,        └► S3 <id>   └► S3 <id>/<sha256>.<ext>
//!    verses, language)
//! ```
//!
//! Three guarantees, each held by a test:
//!
//! - **nothing executable**: the page CSP forbids script anyway; the renderer
//!   never writes any, and every piece of source HTML goes through
//!   [`sanitize`];
//! - **legible in both schemes**: 7:1 for the page's own text, 4.5:1 for
//!   the ten text colours ([`palette::contrast_pairs`]);
//! - **deterministic**: the same input gives the same bytes, so an unchanged
//!   page has the same SHA-256 and is never uploaded twice. Nothing random
//!   or dated is written — not even block ids, which the vault redraws for
//!   unreferenced blocks at every read.

mod assets;
mod html;
mod math;
pub mod palette;
mod render;
mod sanitize;
mod style;

use std::collections::HashMap;
use std::fmt;

use publish_api::{AssetKind, Limits, Manifest, ManifestError};
use uuid::Uuid;

use crate::domain::leaf::Leaf;
use crate::domain::verse::VersePassage;

pub use assets::sniff as sniff_image;
pub use render::linked_leaves;

/// The bytes of a leaf's images, by the name the leaf gives them
/// (`Image.file`, `cover`, `icon`).
pub trait ImageSource {
    fn image(&self, file: &str) -> Option<Vec<u8>>;
}

/// What the app knows about other leaves: the pages it keeps in the
/// synchronized Keychain (`PUBLISH-API.md` § 3), and titles.
pub trait LeafPages {
    /// The URL of the page a leaf is published at, as `POST /pages` gave it
    /// (authoritative: the server builds it from its own environment);
    /// `None` when it is not published.
    fn page_url(&self, leaf: Uuid) -> Option<String>;
    /// A leaf's title, shown for a sub-page block. Never written into a URL.
    fn title(&self, leaf: Uuid) -> Option<String>;
}

/// The verse cache: the latest text of a passage, by reference.
pub trait VerseCache {
    fn passage(&self, reference: &str) -> Option<VersePassage>;
}

/// Draws the diagrams of a leaf: a page runs no script and carries no SVG, so
/// it shows their pictures.
pub trait DiagramSource {
    /// The Mermaid source in the colours of the page (`#rrggbb`), or `None`
    /// when it cannot be drawn: the page shows the source.
    fn diagram(&self, source: &str, paper: &str, ink: &str) -> Option<DiagramPicture>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramPicture {
    /// PNG, usually with more pixels than points.
    pub bytes: Vec<u8>,
    /// In points.
    pub width: u32,
    pub height: u32,
    /// What is written in it, read in its place.
    pub words: String,
}

/// The language of the page: its `lang`, and the few words the page writes
/// by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    French,
    English,
}

impl Language {
    /// `fr`, `fr-FR`, `fr_CA` are French; everything else is English.
    pub fn from_tag(tag: &str) -> Self {
        if tag.trim().to_ascii_lowercase().starts_with("fr") {
            Language::French
        } else {
            Language::English
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            Language::French => "fr",
            Language::English => "en",
        }
    }
}

/// Where a page is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Medium {
    /// By anyone, from the server: nothing private, nothing over its limits.
    Web,
    /// By the writer, on light paper. Pictures are named, not carried: the
    /// host reads each when the page asks for it, at the size it is drawn.
    Paper,
}

/// The address of a picture on paper: `/picture/<file, percent-encoded>`.
pub const PAPER_PICTURES: &str = "/picture/";

/// Everything a render needs besides the leaf.
pub struct PageContext<'a> {
    /// The id `POST /pages` reserved: images are served under `/<id>/`, so it
    /// is known before the render (`PUBLISH-API.md` § 2).
    pub page_id: &'a str,
    pub images: &'a dyn ImageSource,
    pub leaves: &'a dyn LeafPages,
    pub verses: &'a dyn VerseCache,
    pub diagrams: &'a dyn DiagramSource,
    pub language: Language,
    /// Shown in the tab title and the footer, when the writer gave one.
    pub site_title: Option<&'a str>,
    /// Checked on the manifest, so the app can name the limit before asking.
    pub limits: Limits,
    pub medium: Medium,
}

/// A ready-made [`ImageSource`] + [`LeafPages`] + [`VerseCache`], for tests
/// and for callers that already hold everything in memory.
#[derive(Debug, Clone, Default)]
pub struct PageResources {
    pub images: HashMap<String, Vec<u8>>,
    /// Page URLs of the published leaves.
    pub pages: HashMap<Uuid, String>,
    pub titles: HashMap<Uuid, String>,
    pub passages: HashMap<String, VersePassage>,
    /// Pictures of the diagrams, by source.
    pub diagrams: HashMap<String, DiagramPicture>,
}

impl DiagramSource for PageResources {
    fn diagram(&self, source: &str, _paper: &str, _ink: &str) -> Option<DiagramPicture> {
        self.diagrams.get(source).cloned()
    }
}

impl ImageSource for PageResources {
    fn image(&self, file: &str) -> Option<Vec<u8>> {
        self.images.get(file).cloned()
    }
}

impl LeafPages for PageResources {
    fn page_url(&self, leaf: Uuid) -> Option<String> {
        self.pages.get(&leaf).cloned()
    }
    fn title(&self, leaf: Uuid) -> Option<String> {
        self.titles.get(&leaf).cloned()
    }
}

impl VerseCache for PageResources {
    fn passage(&self, reference: &str) -> Option<VersePassage> {
        self.passages.get(reference).cloned()
    }
}

impl PageResources {
    /// A context over these resources, with the default limits.
    pub fn context<'a>(
        &'a self,
        page_id: &'a str,
        language: Language,
        site_title: Option<&'a str>,
    ) -> PageContext<'a> {
        PageContext {
            page_id,
            images: self,
            leaves: self,
            verses: self,
            diagrams: self,
            language,
            site_title,
            limits: Limits::default(),
            medium: Medium::Web,
        }
    }
}

/// One image of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    /// `<sha256>.<ext>`: served at `/<page id>/<name>`.
    pub name: String,
    pub kind: AssetKind,
    /// For the upload; derived from `kind`, never sent in the manifest.
    pub content_type: &'static str,
    pub sha256: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedPage {
    pub html: String,
    /// Sorted by name, one per distinct image.
    pub assets: Vec<Asset>,
    /// The body of `PUT /pages/{id}`, already validated against the limits.
    pub manifest: Manifest,
}

/// Why a leaf cannot be published as it is. Each says what the app shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    /// Not an id `POST /pages` could have given.
    InvalidPageId { page_id: String },
    /// An image the leaf shows is not available (not downloaded, deleted).
    MissingImage { file: String },
    /// An image in a format pages do not carry: SVG (it can hold script),
    /// HEIC (to convert to JPEG first), anything not JPEG/PNG/GIF/WebP.
    UnsupportedImage { file: String, format: String },
    /// Over one of the limits of `PUBLISH-API.md` § 7.
    TooLarge(ManifestError),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPageId { page_id } => write!(f, "{page_id:?} is not a page id"),
            Self::MissingImage { file } => write!(f, "image {file} is not available"),
            Self::UnsupportedImage { file, format } => write!(
                f,
                "image {file} is {format}: pages carry only JPEG, PNG, GIF and WebP"
            ),
            Self::TooLarge(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for RenderError {}

/// Renders `leaf` as one self-contained page.
pub fn render_page(leaf: &Leaf, context: &PageContext<'_>) -> Result<RenderedPage, RenderError> {
    render::render(leaf, context)
}
