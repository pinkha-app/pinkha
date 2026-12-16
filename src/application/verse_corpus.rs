//! Port to the ONT corpus: what the verse use cases need from it, in
//! Pinkha's own terms. The adapter that speaks the corpus's wire format and
//! goes to the network lives in `infrastructure::ont_corpus`; tests use an
//! in-memory source.

use crate::application::error::PinkhaError;
use crate::domain::verse::PassageVerse;

/// A book file listed by the corpus manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorpusBookEntry {
    pub id: String,
    /// Path of the book file, relative to the corpus root.
    pub path: String,
    /// Changes whenever the book's text changes.
    pub fingerprint: String,
}

/// The manifest, already checked to be of a contract this code reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorpusManifest {
    pub books: Vec<CorpusBookEntry>,
    /// The table of contents, when the corpus publishes one.
    pub plan_path: Option<String>,
}

impl CorpusManifest {
    pub fn book(&self, id: &str) -> Option<&CorpusBookEntry> {
        self.books.iter().find(|b| b.id == id)
    }
}

/// One book, read from its file.
#[derive(Debug, Clone, PartialEq)]
pub struct CorpusBook {
    pub id: String,
    pub title: String,
    pub french: Option<String>,
    pub hebrew: Option<String>,
    pub units: Vec<CorpusUnit>,
}

/// One unit of a book: a chapter, or several (`bereshit-7` is 7–8).
#[derive(Debug, Clone, PartialEq)]
pub struct CorpusUnit {
    pub id: String,
    pub n: u32,
    pub title: String,
    pub verses: Vec<PassageVerse>,
}

/// A book as the verse picker lists it: no text, only what to choose from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogBook {
    pub id: String,
    pub title: String,
    pub french: Option<String>,
    pub hebrew: Option<String>,
    pub units: Vec<CatalogUnit>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogUnit {
    pub id: String,
    pub n: u32,
    pub title: String,
    pub verse_count: u32,
}

/// Where verse text comes from.
pub trait CorpusSource {
    /// The current manifest. Refuses a manifest whose contract this code
    /// does not know: better keep the cached text than misread a new one.
    fn manifest(&self) -> Result<CorpusManifest, PinkhaError>;

    /// The book behind a manifest entry.
    fn book(&self, entry: &CorpusBookEntry) -> Result<CorpusBook, PinkhaError>;

    /// The table of contents, if the manifest names one and it reads.
    /// `None` lets the caller build the catalogue from the books instead.
    fn plan(&self, manifest: &CorpusManifest) -> Option<Vec<CatalogBook>>;
}
