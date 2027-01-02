//! Verse blocks of the ONT Bible on the [`PinkhaApi`] facade.
//!
//! All three calls may reach the network, so they are synchronous and
//! block on the process-wide Tokio runtime, like the Notion import (see
//! `extractors::tokio_runtime`). Swift calls them from `Task.detached`.
//!
//! `cache_dir` is where corpus files are kept between launches (the app's
//! Caches folder): the network is only needed for what changed.

use serde::Serialize;
use serde_json::json;

use crate::application::use_cases;
use crate::application::verse_corpus::{CatalogBook, CorpusSource};
use crate::domain::leaf::BlockContent;
use crate::domain::verse::VerseReference;
use crate::infrastructure::ont_corpus::{CorpusRoot, ONT_CORPUS_ROOT, OntCorpus};

use super::extractors::tokio_runtime;
use super::validation::{parse_uuid, validate_string};
use super::{PinkhaApi, PinkhaError};

/// Where an address of the ONT site opens in the ONT Bible app; `None` for
/// any address that is not a passage.
pub fn ont_app_url(web_url: String) -> Option<String> {
    VerseReference::from_web_url(&web_url).map(|r| r.app_url())
}

fn live_corpus(cache_dir: &str) -> Result<OntCorpus, PinkhaError> {
    validate_string(cache_dir, "cache_dir")?;
    Ok(OntCorpus::new(
        CorpusRoot::Remote(ONT_CORPUS_ROOT.to_string()),
        cache_dir,
        tokio_runtime(),
    ))
}

#[derive(Serialize)]
struct CatalogBookJson {
    id: String,
    title: String,
    french: Option<String>,
    hebrew: Option<String>,
    units: Vec<CatalogUnitJson>,
}

#[derive(Serialize)]
struct CatalogUnitJson {
    id: String,
    n: u32,
    title: String,
    verse_count: u32,
}

fn catalog_json(books: Vec<CatalogBook>) -> Result<String, PinkhaError> {
    let books: Vec<CatalogBookJson> = books
        .into_iter()
        .map(|b| CatalogBookJson {
            id: b.id,
            title: b.title,
            french: b.french,
            hebrew: b.hebrew,
            units: b
                .units
                .into_iter()
                .map(|u| CatalogUnitJson {
                    id: u.id,
                    n: u.n,
                    title: u.title,
                    verse_count: u.verse_count,
                })
                .collect(),
        })
        .collect();
    Ok(serde_json::to_string(&books).map_err(crate::application::error::PinkhaError::from)?)
}

impl PinkhaApi {
    /// The books and units of the ONT Bible that can be quoted, as JSON:
    /// `[{id, title, french, hebrew, units: [{id, n, title, verse_count}]}]`.
    pub fn ont_verse_catalog(&self, cache_dir: String) -> Result<String, PinkhaError> {
        self.ont_verse_catalog_from(&live_corpus(&cache_dir)?)
    }

    /// The content of a new verse block for `reference`, text included, as
    /// the JSON `add_block` takes.
    pub fn ont_verse_block(
        &self,
        reference: String,
        cache_dir: String,
    ) -> Result<String, PinkhaError> {
        self.ont_verse_block_from(reference, &live_corpus(&cache_dir)?)
    }

    /// Brings the leaf's verse blocks up to the corpus's current text.
    /// Returns the blocks that changed, as JSON: `[{block_id, content}]`,
    /// `content` being the block's new `BlockContent`.
    pub fn refresh_leaf_verses(
        &self,
        leaf_id: String,
        cache_dir: String,
    ) -> Result<String, PinkhaError> {
        self.refresh_leaf_verses_from(leaf_id, &live_corpus(&cache_dir)?)
    }

    /// Where `reference` reads on the ONT site.
    pub fn ont_verse_web_url(&self, reference: String) -> Result<String, PinkhaError> {
        validate_string(&reference, "reference")?;
        VerseReference::parse(&reference)
            .map(|r| r.web_url())
            .map_err(|e| PinkhaError::InvalidOperation {
                detail: format!("not a verse reference: {:?}", e.0),
            })
    }

    // The same three, against any corpus: tests use a local folder. Not in
    // the UDL.

    pub fn ont_verse_catalog_from(&self, source: &dyn CorpusSource) -> Result<String, PinkhaError> {
        catalog_json(use_cases::corpus_catalog(source)?)
    }

    pub fn ont_verse_block_from(
        &self,
        reference: String,
        source: &dyn CorpusSource,
    ) -> Result<String, PinkhaError> {
        validate_string(&reference, "reference")?;
        let passage = use_cases::resolve_passage(source, &reference, None)?;
        let content = BlockContent::Verse { reference, passage };
        Ok(
            serde_json::to_string(&content)
                .map_err(crate::application::error::PinkhaError::from)?,
        )
    }

    pub fn refresh_leaf_verses_from(
        &self,
        leaf_id: String,
        source: &dyn CorpusSource,
    ) -> Result<String, PinkhaError> {
        let leaf = parse_uuid(&leaf_id)?;
        let changed = use_cases::refresh_leaf_verses(&self.uow(), source, leaf)?;
        let changed: Vec<_> = changed
            .into_iter()
            .map(|(id, content)| json!({"block_id": id.to_string(), "content": content}))
            .collect();
        Ok(
            serde_json::to_string(&changed)
                .map_err(crate::application::error::PinkhaError::from)?,
        )
    }
}
