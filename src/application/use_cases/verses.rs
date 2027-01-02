//! Verse blocks: turning a reference into text, keeping that text current,
//! and listing what can be quoted.

use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::application::unit_of_work::UnitOfWork;
use crate::application::verse_corpus::{CatalogBook, CatalogUnit, CorpusSource};
use crate::domain::leaf::{Block, BlockContent};
use crate::domain::verse::{VersePassage, VerseReference};

use super::blocks::update_block;

/// The text of `reference`, or `None` when the book has not changed since
/// `known_fingerprint` — the caller's copy is still the current text.
pub fn resolve_passage(
    source: &dyn CorpusSource,
    reference: &str,
    known_fingerprint: Option<&str>,
) -> Result<Option<VersePassage>, PinkhaError> {
    let parsed = VerseReference::parse(reference)
        .map_err(|e| PinkhaError::InvalidOperation(format!("not a verse reference: {:?}", e.0)))?;
    let manifest = source.manifest()?;
    let entry = manifest.book(&parsed.book).ok_or_else(|| {
        PinkhaError::InvalidOperation(format!("the ONT corpus has no book {:?}", parsed.book))
    })?;
    if known_fingerprint == Some(entry.fingerprint.as_str()) {
        return Ok(None);
    }
    let book = source.book(entry)?;
    let unit = book
        .units
        .iter()
        .find(|u| u.id == parsed.unit)
        .ok_or_else(|| {
            PinkhaError::InvalidOperation(format!("{:?} has no unit {:?}", book.id, parsed.unit))
        })?;
    let verses: Vec<_> = unit
        .verses
        .iter()
        .filter(|v| parsed.verses.as_ref().is_none_or(|set| set.contains(v.n)))
        .cloned()
        .collect();
    if verses.is_empty() {
        return Err(PinkhaError::InvalidOperation(format!(
            "{reference:?} names no verse of {:?}",
            unit.id
        )));
    }
    Ok(Some(VersePassage {
        book_title: book.title.clone(),
        book_french: book.french.clone(),
        unit_number: unit.n,
        verses,
        fingerprint: entry.fingerprint.clone(),
    }))
}

/// The books and units a verse can be quoted from, in the corpus's order.
pub fn corpus_catalog(source: &dyn CorpusSource) -> Result<Vec<CatalogBook>, PinkhaError> {
    let manifest = source.manifest()?;
    if let Some(plan) = source.plan(&manifest) {
        // The plan lists books still empty; only the published ones can be
        // quoted.
        let listed: Vec<_> = plan
            .into_iter()
            .filter(|b| manifest.book(&b.id).is_some() && !b.units.is_empty())
            .collect();
        if !listed.is_empty() {
            return Ok(listed);
        }
    }
    let mut books = Vec::new();
    for entry in &manifest.books {
        let book = source.book(entry)?;
        books.push(CatalogBook {
            id: book.id,
            title: book.title,
            french: book.french,
            hebrew: book.hebrew,
            units: book
                .units
                .into_iter()
                .filter(|u| !u.verses.is_empty())
                .map(|u| CatalogUnit {
                    verse_count: u.verses.len() as u32,
                    id: u.id,
                    n: u.n,
                    title: u.title,
                })
                .collect(),
        });
    }
    Ok(books)
}

/// Brings every verse block of a leaf up to the corpus's current text and
/// returns the blocks that changed, with their new content.
///
/// The network is read before any write, and each block is written on its
/// own: a long fetch never holds the leaf while the user types elsewhere.
/// A block whose passage is gone keeps its last text — a quotation that
/// disappears from a note is worse than one that is a few days old.
pub fn refresh_leaf_verses(
    uow: &dyn UnitOfWork,
    source: &dyn CorpusSource,
    leaf_id: Uuid,
) -> Result<Vec<(Uuid, BlockContent)>, PinkhaError> {
    let leaf = uow.leaves().load(leaf_id)?;
    let mut stale = Vec::new();
    collect_verses(&leaf.blocks, &mut stale);
    if stale.is_empty() {
        return Ok(Vec::new());
    }
    // One manifest for the whole leaf; an unreadable one stops here, cache
    // untouched.
    source.manifest()?;

    let mut changed = Vec::new();
    for (block_id, reference, known) in stale {
        let Ok(Some(passage)) = resolve_passage(source, &reference, known.as_deref()) else {
            continue;
        };
        let content = BlockContent::Verse {
            reference,
            passage: Some(passage),
        };
        match update_block(uow, leaf_id, block_id, content.clone()) {
            Ok(()) => changed.push((block_id, content)),
            // Deleted while we were fetching: nothing to refresh.
            Err(PinkhaError::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(changed)
}

fn collect_verses(blocks: &[Block], out: &mut Vec<(Uuid, String, Option<String>)>) {
    for block in blocks {
        if let BlockContent::Verse { reference, passage } = &block.content {
            out.push((
                block.id,
                reference.clone(),
                passage.as_ref().map(|p| p.fingerprint.clone()),
            ));
        }
        collect_verses(&block.children, out);
    }
}

#[cfg(test)]
pub(crate) mod fake {
    use std::cell::{Cell, RefCell};

    use crate::application::error::PinkhaError;
    use crate::application::verse_corpus::{
        CatalogBook, CorpusBook, CorpusBookEntry, CorpusManifest, CorpusSource, CorpusUnit,
    };
    use crate::domain::verse::{PassageRun, PassageVerse, RunTone};

    /// A corpus held in memory. `fingerprint` and `text` can be changed to
    /// play a new publication; `refuse` plays an unknown contract.
    pub struct FakeCorpus {
        pub fingerprint: RefCell<String>,
        pub text: RefCell<String>,
        pub refuse: Cell<bool>,
        pub book_reads: Cell<u32>,
        pub plan: Option<Vec<CatalogBook>>,
    }

    impl FakeCorpus {
        pub fn new() -> Self {
            Self {
                fingerprint: RefCell::new("aaa".into()),
                text: RefCell::new("Quand".into()),
                refuse: Cell::new(false),
                book_reads: Cell::new(0),
                plan: None,
            }
        }
    }

    pub fn verse(n: u32, text: &str) -> PassageVerse {
        PassageVerse {
            n,
            runs: vec![PassageRun::Text {
                text: text.into(),
                italic: false,
                strong: false,
                tone: RunTone::Plain,
            }],
        }
    }

    impl CorpusSource for FakeCorpus {
        fn manifest(&self) -> Result<CorpusManifest, PinkhaError> {
            if self.refuse.get() {
                return Err(PinkhaError::InvalidOperation("unknown contract 5".into()));
            }
            Ok(CorpusManifest {
                books: vec![CorpusBookEntry {
                    id: "bereshit".into(),
                    path: "livres/bereshit.json".into(),
                    fingerprint: self.fingerprint.borrow().clone(),
                }],
                plan_path: None,
            })
        }

        fn book(&self, entry: &CorpusBookEntry) -> Result<CorpusBook, PinkhaError> {
            self.book_reads.set(self.book_reads.get() + 1);
            let first = self.text.borrow().clone();
            Ok(CorpusBook {
                id: entry.id.clone(),
                title: "Bereshit".into(),
                french: Some("Genèse".into()),
                hebrew: None,
                units: vec![
                    CorpusUnit {
                        id: "bereshit-1".into(),
                        n: 1,
                        title: "Bereshit 1".into(),
                        verses: vec![verse(1, &first), verse(2, "La terre"), verse(3, "Lumière")],
                    },
                    CorpusUnit {
                        id: "bereshit-2".into(),
                        n: 2,
                        title: "Bereshit 2".into(),
                        verses: vec![verse(1, "Ainsi")],
                    },
                ],
            })
        }

        fn plan(&self, _: &CorpusManifest) -> Option<Vec<CatalogBook>> {
            self.plan.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeCorpus;
    use super::*;
    use crate::application::verse_corpus::CatalogUnit;

    #[test]
    fn a_reference_resolves_to_exactly_its_verses() {
        let corpus = FakeCorpus::new();
        let passage = resolve_passage(&corpus, "bereshit/bereshit-1?v=2-3", None)
            .expect("resolve")
            .expect("text");
        assert_eq!(
            passage.verses.iter().map(|v| v.n).collect::<Vec<_>>(),
            [2, 3]
        );
        assert_eq!(passage.label(), "Bereshit 1:2-3");
        assert_eq!(passage.fingerprint, "aaa");

        let whole = resolve_passage(&corpus, "bereshit/bereshit-1", None)
            .expect("resolve")
            .expect("text");
        assert_eq!(whole.verses.len(), 3);
    }

    #[test]
    fn an_unchanged_book_is_not_read_again() {
        let corpus = FakeCorpus::new();
        let known =
            resolve_passage(&corpus, "bereshit/bereshit-1?v=1", Some("aaa")).expect("resolve");
        assert_eq!(known, None);
        assert_eq!(corpus.book_reads.get(), 0);
    }

    #[test]
    fn unknown_books_units_and_verses_are_refused() {
        let corpus = FakeCorpus::new();
        for bad in [
            "shemot/shemot-1?v=1",
            "bereshit/bereshit-9?v=1",
            "bereshit/bereshit-1?v=40-41",
            "bereshit/1?v=1",
            "not a reference",
        ] {
            assert!(resolve_passage(&corpus, bad, None).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_catalogue_comes_from_the_books_when_there_is_no_plan() {
        let corpus = FakeCorpus::new();
        let books = corpus_catalog(&corpus).expect("catalogue");
        assert_eq!(books.len(), 1);
        assert_eq!(
            books[0].units[0],
            CatalogUnit {
                id: "bereshit-1".into(),
                n: 1,
                title: "Bereshit 1".into(),
                verse_count: 3
            }
        );
    }

    #[test]
    fn the_plan_is_preferred_but_only_for_published_books() {
        let mut corpus = FakeCorpus::new();
        let unit = CatalogUnit {
            id: "x-1".into(),
            n: 1,
            title: "X 1".into(),
            verse_count: 3,
        };
        let book = |id: &str, units: Vec<CatalogUnit>| CatalogBook {
            id: id.into(),
            title: id.into(),
            french: None,
            hebrew: None,
            units,
        };
        corpus.plan = Some(vec![
            book("bereshit", vec![unit.clone()]),
            book("shemot", vec![unit.clone()]),
            book("bereshit-empty", vec![]),
        ]);
        let books = corpus_catalog(&corpus).expect("catalogue");
        assert_eq!(
            books.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
            ["bereshit"]
        );
        assert_eq!(
            corpus.book_reads.get(),
            0,
            "the plan spares downloading books"
        );
    }

    #[test]
    fn an_unknown_contract_is_refused() {
        let corpus = FakeCorpus::new();
        corpus.refuse.set(true);
        assert!(resolve_passage(&corpus, "bereshit/bereshit-1?v=1", None).is_err());
        assert!(corpus_catalog(&corpus).is_err());
    }
}
