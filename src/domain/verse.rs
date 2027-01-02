//! Verses of the ONT Bible (La Bible ONT) quoted inside a leaf.
//!
//! A verse block stores a **reference** in the exact form the ONT site
//! reads (`{book}/{unit}?v=1-3`), plus the last text fetched for it so the
//! block still reads offline. The text is Pinkha's own small model of the
//! passage, not the ONT wire format: the corpus may grow node types, and
//! only the adapter that reads it has to follow.
//!
//! Identifiers (`bereshit`, `bereshit-1`) always come from the corpus
//! itself. None is written in the code: the ONT is about to rename its books
//! (`bereshit` → `be-reshit`) and publish a table from old to new.

use serde::{Deserialize, Serialize};

/// Where the passage lives on the ONT site. `/fr/lire/` is the form both
/// ONT readers and the web open (a browser follows its redirect, query
/// included); it is the one the ONT itself shares.
pub const SITE_PASSAGE_ROOT: &str = "https://ontbible.com/fr/lire";

/// How the ONT Bible app opens a passage, its verses already selected.
pub const APP_PASSAGE_ROOT: &str = "ont://read";

/// The hosts the ONT reader has lived on, and the folders it was served
/// from. A link copied from a browser carries the newest, a shared one the
/// oldest.
const SITE_HOSTS: [&str; 3] = ["ontbible.com", "www.ontbible.com", "app.ontbible.com"];
const SITE_READER_FOLDERS: [&str; 4] = ["lire", "bible", "liseuse", "webapp"];

/// Who the text belongs to, shown on every verse block.
pub const ONT_ATTRIBUTION: &str = "La Bible ONT";

/// A passage: one unit of one book, and optionally some of its verses.
///
/// `unit` is the unit's identifier (`bereshit-1`), not its number: units
/// do not follow chapters (`bereshit-7` covers chapters 7 and 8) and the
/// site answers 404 to a bare number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerseReference {
    pub book: String,
    pub unit: String,
    pub verses: Option<VerseSet>,
}

/// Verse numbers inside a unit, apart or in a row: `1-3,7`. ONT numbers
/// verses per unit, from 1, which is also what `?v=` means on the site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerseSet(Vec<VerseRange>);

/// Verses in a row, both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct VerseRange {
    first: u32,
    last: u32,
}

impl VerseSet {
    fn parse(value: &str) -> Option<Self> {
        value
            .split(',')
            .map(VerseRange::parse)
            .collect::<Option<Vec<_>>>()
            .map(Self)
    }

    /// The shortest writing of ascending `numbers`.
    fn of(numbers: impl IntoIterator<Item = u32>) -> Self {
        let mut ranges: Vec<VerseRange> = Vec::new();
        for n in numbers {
            match ranges.last_mut() {
                Some(range) if range.last + 1 == n => range.last = n,
                _ => ranges.push(VerseRange { first: n, last: n }),
            }
        }
        Self(ranges)
    }

    pub fn contains(&self, n: u32) -> bool {
        self.0.iter().any(|r| (r.first..=r.last).contains(&n))
    }

    fn written(&self, separator: &str) -> String {
        self.0
            .iter()
            .map(VerseRange::to_string)
            .collect::<Vec<_>>()
            .join(separator)
    }
}

impl VerseRange {
    fn parse(value: &str) -> Option<Self> {
        let (first, last) = match value.split_once('-') {
            Some((a, b)) => (a.parse().ok()?, b.parse().ok()?),
            None => {
                let n = value.parse().ok()?;
                (n, n)
            }
        };
        (first >= 1 && first <= last).then_some(Self { first, last })
    }
}

impl std::fmt::Display for VerseRange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.first == self.last {
            write!(f, "{}", self.first)
        } else {
            write!(f, "{}-{}", self.first, self.last)
        }
    }
}

/// Why a reference string was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidVerseReference(pub String);

impl VerseReference {
    /// Reads `book/unit`, `book/unit?v=7` or `book/unit?v=1-3,7`.
    pub fn parse(input: &str) -> Result<Self, InvalidVerseReference> {
        let refuse = || InvalidVerseReference(input.to_string());
        let (path, query) = match input.trim().split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (input.trim(), None),
        };
        let (book, unit) = path.split_once('/').ok_or_else(refuse)?;
        let is_identifier = |s: &str| {
            !s.is_empty()
                && s.chars()
                    .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        };
        if !is_identifier(book) || !is_identifier(unit) {
            return Err(refuse());
        }
        let verses = match query {
            None => None,
            Some(query) => {
                let value = query.strip_prefix("v=").ok_or_else(refuse)?;
                Some(VerseSet::parse(value).ok_or_else(refuse)?)
            }
        };
        Ok(Self {
            book: book.to_string(),
            unit: unit.to_string(),
            verses,
        })
    }

    /// The link to the passage on the ONT site.
    pub fn web_url(&self) -> String {
        format!("{SITE_PASSAGE_ROOT}/{self}")
    }

    /// The link to the passage in the ONT Bible app.
    pub fn app_url(&self) -> String {
        format!("{APP_PASSAGE_ROOT}/{self}")
    }

    /// The passage an address of the ONT site leads to; `None` for any other
    /// page, the site's own included.
    pub fn from_web_url(url: &str) -> Option<Self> {
        let address = url.trim().strip_prefix("https://")?;
        let address = address.split('#').next()?;
        let (host, path) = address.split_once('/')?;
        let (_language, page) = path.split_once('/')?;
        let (folder, reference) = page.split_once('/')?;
        (SITE_HOSTS.contains(&host) && SITE_READER_FOLDERS.contains(&folder))
            .then(|| Self::parse(reference).ok())
            .flatten()
    }
}

impl std::fmt::Display for VerseReference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.book, self.unit)?;
        match &self.verses {
            Some(verses) => write!(f, "?v={}", verses.written(",")),
            None => Ok(()),
        }
    }
}

/// The text of a passage as last fetched, kept in the block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VersePassage {
    /// Book title as the ONT writes it (`Bereshit`).
    pub book_title: String,
    /// The usual French name (`Genèse`), when the corpus gives one.
    #[serde(default)]
    pub book_french: Option<String>,
    /// The unit's number, for the label (`Bereshit 1:1-3`).
    pub unit_number: u32,
    pub verses: Vec<PassageVerse>,
    /// The book file's fingerprint in the corpus manifest when this text
    /// was taken. A different fingerprint means the text may have changed.
    pub fingerprint: String,
}

impl VersePassage {
    /// `Bereshit 1:1-3, 7`, the label the ONT site gives the same passage.
    pub fn label(&self) -> String {
        let unit = format!("{} {}", self.book_title, self.unit_number);
        if self.verses.is_empty() {
            return unit;
        }
        let verses = VerseSet::of(self.verses.iter().map(|v| v.n));
        format!("{unit}:{}", verses.written(", "))
    }

    /// The reading text, glosses left out: what search matches and what a
    /// Markdown export shows. Hebrew stays, after its transliteration.
    pub fn plain_text(&self) -> String {
        self.verses
            .iter()
            .map(|v| format!("{} {}", v.n, runs_plain_text(&v.runs).trim()))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// One verse of a passage.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PassageVerse {
    pub n: u32,
    pub runs: Vec<PassageRun>,
}

/// A piece of verse text. Flat on purpose: the corpus nests emphasis
/// inside emphasis, and a renderer only needs to know how each piece looks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum PassageRun {
    Text {
        text: String,
        #[serde(default)]
        italic: bool,
        #[serde(default)]
        strong: bool,
        #[serde(default)]
        tone: RunTone,
    },
    /// Hebrew, with its transliteration when the corpus gives one. The ONT
    /// reader shows it as `(translit / עברית)`.
    Hebrew {
        #[serde(default)]
        transliteration: Option<String>,
        hebrew: String,
    },
    /// The translator's note on the word before it. Closed by default,
    /// opened on tap.
    Gloss {
        runs: Vec<PassageRun>,
    },
    LineBreak,
}

/// What a piece of text designates, which sets its colour.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunTone {
    #[default]
    Plain,
    /// A word the ONT leaves untranslated (`ʾElohim`).
    Term,
    /// A name (`ʿEden`).
    Name,
    /// A reference to another passage (`Deutéronome 32:11`).
    CrossReference,
}

fn runs_plain_text(runs: &[PassageRun]) -> String {
    runs.iter()
        .map(|run| match run {
            PassageRun::Text { text, .. } => text.clone(),
            PassageRun::Hebrew {
                transliteration: Some(t),
                hebrew,
            } => format!("({t} / {hebrew})"),
            PassageRun::Hebrew {
                transliteration: None,
                hebrew,
            } => hebrew.clone(),
            PassageRun::Gloss { .. } => String::new(),
            PassageRun::LineBreak => " ".to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_reads_and_writes_the_site_form() {
        for text in [
            "bereshit/bereshit-1",
            "bereshit/bereshit-1?v=7",
            "bereshit/bereshit-1?v=1-3",
            "bereshit/bereshit-1?v=1-3,7,9-10",
        ] {
            let reference = VerseReference::parse(text).expect(text);
            assert_eq!(reference.to_string(), text);
        }
        let verses = VerseReference::parse("be-reshit/be-reshit-2?v=4-6,9")
            .expect("ascii renamed ids")
            .verses
            .expect("verses");
        let named: Vec<u32> = (1..12).filter(|&n| verses.contains(n)).collect();
        assert_eq!(named, [4, 5, 6, 9]);
    }

    #[test]
    fn a_reference_refuses_what_the_site_would_not_read() {
        for bad in [
            "",
            "bereshit",
            "bereshit/",
            "/bereshit-1",
            "bereshit/bereshit-1?v=",
            "bereshit/bereshit-1?v=3-1",
            "bereshit/bereshit-1?v=0",
            "bereshit/bereshit-1?v=1,",
            "bereshit/bereshit-1?x=1",
            "bereshit/../etc",
            "bereshit/bereshit-1/extra",
        ] {
            assert!(
                VerseReference::parse(bad).is_err(),
                "{bad:?} should be refused"
            );
        }
    }

    #[test]
    fn the_link_opens_the_passage_on_the_ont_site() {
        let reference = VerseReference::parse("bereshit/bereshit-1?v=1-3").expect("ref");
        assert_eq!(
            reference.web_url(),
            "https://ontbible.com/fr/lire/bereshit/bereshit-1?v=1-3"
        );
    }

    #[test]
    fn an_address_of_the_site_opens_the_same_passage_in_the_app() {
        let app_url = |url| VerseReference::from_web_url(url).map(|r| r.app_url());
        for address in [
            "https://ontbible.com/fr/lire/bereshit/bereshit-1?v=1-3",
            "https://app.ontbible.com/fr/bible/bereshit/bereshit-1?v=1-3",
            "https://ontbible.com/fr/liseuse/bereshit/bereshit-1?v=1-3#top",
        ] {
            assert_eq!(
                app_url(address).as_deref(),
                Some("ont://read/bereshit/bereshit-1?v=1-3"),
                "{address}"
            );
        }
        for other in [
            "https://ontbible.com",
            "https://ontbible.com/fr/privacy",
            "https://ontbible.com/fr/liseuse/compte",
            "https://ontbible.com.evil.example/fr/lire/bereshit/bereshit-1",
            "https://example.com/fr/lire/bereshit/bereshit-1",
            "ont://read/bereshit/bereshit-1",
        ] {
            assert_eq!(app_url(other), None, "{other}");
        }
    }

    fn passage(numbers: &[u32]) -> VersePassage {
        VersePassage {
            book_title: "Bereshit".into(),
            book_french: Some("Genèse".into()),
            unit_number: 1,
            verses: numbers
                .iter()
                .map(|&n| PassageVerse {
                    n,
                    runs: vec![
                        PassageRun::Text {
                            text: "Quand ".into(),
                            italic: false,
                            strong: false,
                            tone: RunTone::Plain,
                        },
                        PassageRun::Hebrew {
                            transliteration: Some("bereshit".into()),
                            hebrew: "בְּרֵאשִׁית".into(),
                        },
                        PassageRun::Gloss {
                            runs: vec![PassageRun::Text {
                                text: "hidden note".into(),
                                italic: false,
                                strong: false,
                                tone: RunTone::Plain,
                            }],
                        },
                    ],
                })
                .collect(),
            fingerprint: "ca2599f9c13c".into(),
        }
    }

    #[test]
    fn the_label_matches_the_site() {
        assert_eq!(passage(&[1, 2, 3]).label(), "Bereshit 1:1-3");
        assert_eq!(passage(&[7]).label(), "Bereshit 1:7");
        assert_eq!(passage(&[1, 2, 3, 7]).label(), "Bereshit 1:1-3, 7");
    }

    #[test]
    fn plain_text_keeps_the_hebrew_and_leaves_glosses_closed() {
        let text = passage(&[1]).plain_text();
        assert_eq!(text, "1 Quand (bereshit / בְּרֵאשִׁית)");
        assert!(!text.contains("hidden note"));
    }

    #[test]
    fn a_passage_round_trips_and_tolerates_missing_optional_fields() {
        let full = passage(&[1, 2]);
        let back: VersePassage =
            serde_json::from_str(&serde_json::to_string(&full).expect("json")).expect("parse");
        assert_eq!(back, full);

        let minimal = r#"{"book_title":"Chanokh","unit_number":2,"fingerprint":"x",
            "verses":[{"n":1,"runs":[{"kind":"Text","text":"a"},{"kind":"Hebrew","hebrew":"א"},{"kind":"LineBreak"}]}]}"#;
        let parsed: VersePassage = serde_json::from_str(minimal).expect("minimal passage");
        assert_eq!(parsed.book_french, None);
        assert_eq!(parsed.plain_text(), "1 aא");
    }
}
