//! Reads the ONT Bible's public corpus (`https://ontbible.com/corpus/`).
//!
//! ```text
//! manifeste.json            schema 2, contrat 4, cache 5 min, ETag
//!   livres.<id>.chemin      livres/<id>.<fingerprint>.json   cache 1 year
//!   fichiers.plan.chemin    plan.<fingerprint>.json          table of contents
//! ```
//!
//! Book and plan files are named by their fingerprint, so a file once
//! downloaded never changes: it is kept on disk and read from there. Only
//! the manifest is asked again, conditionally, at most every five minutes.
//!
//! The wire format belongs to the ONT; this module is the only place that
//! knows it. It reads what it finds and tolerates what is missing: the ONT
//! may drop an optional field (`cible` is omitted when the target book is
//! not translated) and adds fields only with a new `contrat`, which this
//! code then refuses until it learns to read it.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::application::error::PinkhaError;
use crate::application::verse_corpus::{
    CatalogBook, CatalogUnit, CorpusBook, CorpusBookEntry, CorpusManifest, CorpusSource, CorpusUnit,
};
use crate::domain::verse::{PassageRun, PassageVerse, RunTone};

/// The public corpus of the ONT Bible.
pub const ONT_CORPUS_ROOT: &str = "https://ontbible.com/corpus/";

const MANIFEST: &str = "manifeste.json";
const MANIFEST_ETAG: &str = "manifeste.etag";

/// The manifest's own version number.
const KNOWN_SCHEMA: u64 = 2;
/// The node format this code reads. A new number means the ONT changed
/// what a node can be; reading on would mean guessing.
const KNOWN_CONTRACTS: &[u64] = &[4];

/// Same as the manifest's `Cache-Control: max-age=300`.
const MANIFEST_FRESHNESS: Duration = Duration::from_secs(300);

// ── Wire format → Pinkha's model (pure) ──────────────────────────────────────

fn refuse(what: impl Into<String>) -> PinkhaError {
    PinkhaError::InvalidOperation(what.into())
}

/// Reads the manifest and checks it is one this code understands.
pub fn parse_manifest(bytes: &[u8]) -> Result<CorpusManifest, PinkhaError> {
    let root: Value = serde_json::from_slice(bytes)?;
    let schema = root.get("schema").and_then(Value::as_u64);
    if schema != Some(KNOWN_SCHEMA) {
        return Err(refuse(format!(
            "ONT corpus manifest schema {schema:?}, this version of Pinkha reads {KNOWN_SCHEMA}"
        )));
    }
    let contract = root.get("contrat").and_then(Value::as_u64);
    if !contract.is_some_and(|c| KNOWN_CONTRACTS.contains(&c)) {
        return Err(refuse(format!(
            "ONT corpus contract {contract:?}, this version of Pinkha reads {KNOWN_CONTRACTS:?}"
        )));
    }
    let entry = |v: &Value| -> Option<(String, String)> {
        Some((
            safe_relative_path(v.get("chemin")?.as_str()?)?,
            v.get("empreinte")?.as_str()?.to_string(),
        ))
    };
    let books = root
        .get("livres")
        .and_then(Value::as_object)
        .map(|livres| {
            livres
                .iter()
                .filter_map(|(id, v)| {
                    let (path, fingerprint) = entry(v)?;
                    Some(CorpusBookEntry {
                        id: id.clone(),
                        path,
                        fingerprint,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let plan_path = root
        .get("fichiers")
        .and_then(|f| f.get("plan"))
        .and_then(entry)
        .map(|(path, _)| path);
    Ok(CorpusManifest { books, plan_path })
}

/// A manifest path is joined to a URL and to the cache folder: refuse
/// anything that could climb out of either.
fn safe_relative_path(path: &str) -> Option<String> {
    let ok = !path.is_empty()
        && !path.starts_with('/')
        && path.split('/').all(|part| {
            !part.is_empty()
                && part != ".."
                && part
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
        });
    ok.then(|| path.to_string())
}

fn text_field(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn number_field(v: &Value, key: &str) -> Option<u32> {
    v.get(key)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
}

/// Reads a book file: its titles and, per unit, its verses.
pub fn parse_book(bytes: &[u8]) -> Result<CorpusBook, PinkhaError> {
    let root: Value = serde_json::from_slice(bytes)?;
    let id = text_field(&root, "id").ok_or_else(|| refuse("ONT book without an id"))?;
    let units = root
        .get("chapters")
        .and_then(Value::as_array)
        .map(|chapters| chapters.iter().filter_map(parse_unit).collect())
        .unwrap_or_default();
    Ok(CorpusBook {
        title: text_field(&root, "title").unwrap_or_else(|| id.clone()),
        french: text_field(&root, "french"),
        hebrew: text_field(&root, "hebrew"),
        id,
        units,
    })
}

fn parse_unit(chapter: &Value) -> Option<CorpusUnit> {
    let id = text_field(chapter, "id")?;
    let n = number_field(chapter, "n")?;
    let verses = chapter
        .get("blocks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|b| b.get("t").and_then(Value::as_str) == Some("verses"))
        .filter_map(|b| b.get("verses").and_then(Value::as_array))
        .flatten()
        .filter_map(|v| {
            Some(PassageVerse {
                n: number_field(v, "n")?,
                runs: nodes_to_runs(v.get("nodes")?.as_array()?),
            })
        })
        .collect();
    Some(CorpusUnit {
        title: text_field(chapter, "title").unwrap_or_else(|| id.clone()),
        id,
        n,
        verses,
    })
}

#[derive(Clone, Copy, Default)]
struct Style {
    italic: bool,
    strong: bool,
    tone: RunTone,
}

/// The corpus's nested nodes, flattened into styled runs.
pub fn nodes_to_runs(nodes: &[Value]) -> Vec<PassageRun> {
    let mut runs = Vec::new();
    push_nodes(nodes, Style::default(), true, &mut runs);
    runs
}

fn push_nodes(nodes: &[Value], style: Style, glosses_allowed: bool, out: &mut Vec<PassageRun>) {
    for node in nodes {
        push_node(node, style, glosses_allowed, out);
    }
}

fn push_node(node: &Value, style: Style, glosses_allowed: bool, out: &mut Vec<PassageRun>) {
    let children = node.get("children").and_then(Value::as_array);
    let value = node.get("v").and_then(Value::as_str);
    let toned = |tone| Style { tone, ..style };
    match node.get("t").and_then(Value::as_str).unwrap_or_default() {
        "break" => out.push(PassageRun::LineBreak),
        "em" => push_nodes(
            children.map_or(&[][..], |c| c),
            Style {
                italic: true,
                ..style
            },
            glosses_allowed,
            out,
        ),
        "accentuation" => push_nodes(
            children.map_or(&[][..], |c| c),
            Style {
                strong: true,
                ..style
            },
            glosses_allowed,
            out,
        ),
        "translit" => {
            if let Some(hebrew) = text_field(node, "hebrew") {
                out.push(PassageRun::Hebrew {
                    transliteration: text_field(node, "translit"),
                    hebrew,
                });
            }
        }
        "heb" => {
            if let Some(hebrew) = value.filter(|v| !v.is_empty()) {
                out.push(PassageRun::Hebrew {
                    transliteration: None,
                    hebrew: hebrew.to_string(),
                });
            }
        }
        "gloss" if glosses_allowed => {
            let mut inner = Vec::new();
            push_nodes(
                children.map_or(&[][..], |c| c),
                Style::default(),
                false,
                &mut inner,
            );
            if !inner.is_empty() {
                out.push(PassageRun::Gloss { runs: inner });
            }
        }
        "term" => push_text(value, toned(RunTone::Term), out),
        "shem" => push_text(value, toned(RunTone::Name), out),
        "reference" | "renvoi" => push_text(
            value.or_else(|| node.get("label").and_then(Value::as_str)),
            toned(RunTone::CrossReference),
            out,
        ),
        // `text`, `link`, a gloss inside a gloss, and any node type a
        // later contract adds: keep its words, drop its meaning.
        _ => match children {
            Some(children) => push_nodes(children, style, glosses_allowed, out),
            None => push_text(value, style, out),
        },
    }
}

fn push_text(value: Option<&str>, style: Style, out: &mut Vec<PassageRun>) {
    let Some(text) = value.filter(|v| !v.is_empty()) else {
        return;
    };
    // Neighbours with the same look are one run: smaller blocks, and a
    // renderer that never splits a word across two runs.
    if let Some(PassageRun::Text {
        text: previous,
        italic,
        strong,
        tone,
    }) = out.last_mut()
        && *italic == style.italic
        && *strong == style.strong
        && *tone == style.tone
    {
        previous.push_str(text);
        return;
    }
    out.push(PassageRun::Text {
        text: text.to_string(),
        italic: style.italic,
        strong: style.strong,
        tone: style.tone,
    });
}

/// Reads the table of contents. `None` when it is missing or unreadable:
/// the catalogue then comes from the books.
pub fn parse_plan(bytes: &[u8]) -> Option<Vec<CatalogBook>> {
    let root: Value = serde_json::from_slice(bytes).ok()?;
    let mut books = Vec::new();
    for corpus in root.get("corpora")?.as_array()? {
        for mode in corpus
            .get("modes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let in_groups = mode
                .get("groups")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|g| g.get("books").and_then(Value::as_array))
                .flatten();
            let direct = mode
                .get("books")
                .and_then(Value::as_array)
                .into_iter()
                .flatten();
            for book in direct.chain(in_groups) {
                let Some(id) = text_field(book, "id") else {
                    continue;
                };
                let units = book
                    .get("chapters")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|u| {
                        let verse_count = number_field(u, "verseCount")?;
                        let unit_id = text_field(u, "id")?;
                        let n = number_field(u, "n")?;
                        (verse_count > 0).then(|| CatalogUnit {
                            n,
                            title: text_field(u, "title").unwrap_or_else(|| unit_id.clone()),
                            id: unit_id,
                            verse_count,
                        })
                    })
                    .collect();
                books.push(CatalogBook {
                    title: text_field(book, "title").unwrap_or_else(|| id.clone()),
                    french: text_field(book, "french"),
                    hebrew: text_field(book, "hebrew"),
                    id,
                    units,
                });
            }
        }
    }
    Some(books)
}

// ── Fetching and caching ─────────────────────────────────────────────────────

/// Where the corpus files are read from.
#[derive(Debug, Clone)]
pub enum CorpusRoot {
    /// The live corpus, over HTTPS.
    Remote(String),
    /// A folder laid out like the corpus — tests, and nothing else.
    Local(PathBuf),
}

/// Starts the name of a file still being written. First in the name, so that
/// it never looks like an older version of a book.
const PARTIAL_PREFIX: &str = ".partial-";

/// The corpus as read from `root`, with files kept in `cache_dir` so that
/// verse blocks can be refreshed and inserted from what was last seen when
/// the network is gone.
pub struct OntCorpus {
    root: CorpusRoot,
    cache_dir: PathBuf,
    runtime: &'static tokio::runtime::Runtime,
}

struct FreshManifest {
    root: String,
    read_at: Instant,
    manifest: CorpusManifest,
}

/// The manifest last read in this process. Every verse block of a leaf
/// asks for it; one request per five minutes is what its cache header
/// allows.
fn fresh_manifest() -> &'static Mutex<Option<FreshManifest>> {
    static FRESH: OnceLock<Mutex<Option<FreshManifest>>> = OnceLock::new();
    FRESH.get_or_init(|| Mutex::new(None))
}

/// Parsed books by file path. A book file never changes under its name,
/// and parsing the largest one takes longer than reading it.
fn parsed_books() -> &'static Mutex<HashMap<String, Arc<CorpusBook>>> {
    static BOOKS: OnceLock<Mutex<HashMap<String, Arc<CorpusBook>>>> = OnceLock::new();
    BOOKS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_default()
    })
}

enum Fetched {
    Body(Vec<u8>, Option<String>),
    NotModified,
}

impl OntCorpus {
    pub fn new(
        root: CorpusRoot,
        cache_dir: impl Into<PathBuf>,
        runtime: &'static tokio::runtime::Runtime,
    ) -> Self {
        Self {
            root,
            cache_dir: cache_dir.into(),
            runtime,
        }
    }

    fn root_key(&self) -> String {
        match &self.root {
            CorpusRoot::Remote(url) => url.clone(),
            CorpusRoot::Local(dir) => dir.display().to_string(),
        }
    }

    fn fetch(&self, path: &str, etag: Option<&str>) -> Result<Fetched, PinkhaError> {
        match &self.root {
            CorpusRoot::Local(dir) => Ok(Fetched::Body(fs::read(dir.join(path))?, None)),
            CorpusRoot::Remote(base) => {
                let url = format!("{base}{path}");
                self.runtime.block_on(async {
                    let mut request = http().get(&url);
                    if let Some(etag) = etag {
                        request = request.header(reqwest::header::IF_NONE_MATCH, etag);
                    }
                    let response = request.send().await.map_err(network_error)?;
                    if response.status() == reqwest::StatusCode::NOT_MODIFIED {
                        return Ok(Fetched::NotModified);
                    }
                    let response = response.error_for_status().map_err(network_error)?;
                    let etag = response
                        .headers()
                        .get(reqwest::header::ETAG)
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_string);
                    let body = response.bytes().await.map_err(network_error)?;
                    Ok(Fetched::Body(body.to_vec(), etag))
                })
            }
        }
    }

    fn cached(&self, path: &str) -> PathBuf {
        self.cache_dir.join(path)
    }

    fn write_cache(&self, path: &Path, bytes: &[u8]) -> Result<(), PinkhaError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        // Whole or nothing: a half-written manifest would be refused on
        // every launch until the next download. A name per write: a leaf
        // refreshing its verses and the passage picker read the corpus at the
        // same moment, and would take each other's file away.
        static WRITES: AtomicU64 = AtomicU64::new(0);
        let write = WRITES.fetch_add(1, Ordering::Relaxed);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let partial = path.with_file_name(format!("{PARTIAL_PREFIX}{write}-{name}"));
        fs::write(&partial, bytes)?;
        fs::rename(partial, path)?;
        Ok(())
    }

    /// A file named by its fingerprint: from disk when already there,
    /// downloaded once otherwise.
    fn immutable_file(&self, path: &str) -> Result<Vec<u8>, PinkhaError> {
        let local = self.cached(path);
        if let Ok(bytes) = fs::read(&local) {
            return Ok(bytes);
        }
        let Fetched::Body(bytes, _) = self.fetch(path, None)? else {
            return Err(refuse(format!("ONT corpus answered 304 for {path}")));
        };
        self.write_cache(&local, &bytes)?;
        Ok(bytes)
    }

    /// Removes the older files of the same book once a new one is on disk,
    /// so the cache holds one version per book.
    fn drop_older_versions(&self, entry: &CorpusBookEntry) {
        let current = self.cached(&entry.path);
        let (Some(dir), Some(name)) = (current.parent(), current.file_name()) else {
            return;
        };
        let prefix = format!("{}.", entry.id);
        let Ok(files) = fs::read_dir(dir) else { return };
        for file in files.flatten() {
            let other = file.file_name();
            let other = other.to_string_lossy();
            if other.starts_with(&prefix) && *other != *name.to_string_lossy() {
                let _ = fs::remove_file(file.path());
            }
        }
    }
}

fn network_error(e: reqwest::Error) -> PinkhaError {
    PinkhaError::Io(std::io::Error::other(format!("ONT corpus: {e}")))
}

impl CorpusSource for OntCorpus {
    fn manifest(&self) -> Result<CorpusManifest, PinkhaError> {
        let key = self.root_key();
        // A local root is for tests, which publish new versions in a row.
        if matches!(self.root, CorpusRoot::Remote(_))
            && let Ok(fresh) = fresh_manifest().lock()
            && let Some(fresh) = fresh.as_ref()
            && fresh.root == key
            && fresh.read_at.elapsed() < MANIFEST_FRESHNESS
        {
            return Ok(fresh.manifest.clone());
        }

        let on_disk = fs::read(self.cached(MANIFEST)).ok();
        let etag = on_disk
            .as_ref()
            .and_then(|_| fs::read_to_string(self.cached(MANIFEST_ETAG)).ok());
        let manifest = match self.fetch(MANIFEST, etag.as_deref()) {
            Ok(Fetched::Body(bytes, etag)) => {
                // Checked before anything is written: a manifest this code
                // cannot read must not replace one it can.
                let manifest = parse_manifest(&bytes)?;
                self.write_cache(&self.cached(MANIFEST), &bytes)?;
                match etag {
                    Some(etag) => self.write_cache(&self.cached(MANIFEST_ETAG), etag.as_bytes())?,
                    None => {
                        let _ = fs::remove_file(self.cached(MANIFEST_ETAG));
                    }
                }
                manifest
            }
            Ok(Fetched::NotModified) => match &on_disk {
                Some(bytes) => parse_manifest(bytes)?,
                None => return Err(refuse("ONT corpus answered 304 without a cached manifest")),
            },
            // Offline: what was last seen is still the best answer.
            Err(e) => match &on_disk {
                Some(bytes) => return parse_manifest(bytes),
                None => return Err(e),
            },
        };
        if let Ok(mut fresh) = fresh_manifest().lock() {
            *fresh = Some(FreshManifest {
                root: key,
                read_at: Instant::now(),
                manifest: manifest.clone(),
            });
        }
        Ok(manifest)
    }

    fn book(&self, entry: &CorpusBookEntry) -> Result<CorpusBook, PinkhaError> {
        let key = format!("{}|{}", self.root_key(), entry.path);
        if let Ok(books) = parsed_books().lock()
            && let Some(book) = books.get(&key)
        {
            return Ok(book.as_ref().clone());
        }
        let book = parse_book(&self.immutable_file(&entry.path)?)?;
        self.drop_older_versions(entry);
        if let Ok(mut books) = parsed_books().lock() {
            // A handful of books at most; forget them all rather than track
            // which is oldest.
            if books.len() >= 8 {
                books.clear();
            }
            books.insert(key, Arc::new(book.clone()));
        }
        Ok(book)
    }

    fn plan(&self, manifest: &CorpusManifest) -> Option<Vec<CatalogBook>> {
        parse_plan(&self.immutable_file(manifest.plan_path.as_deref()?).ok()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest_json(contract: u64) -> Vec<u8> {
        json!({
            "schema": 2,
            "contrat": contract,
            "fichiers": {"plan": {"chemin": "plan.p1.json", "empreinte": "p1", "octets": 10}},
            "livres": {
                "bereshit": {"chemin": "livres/bereshit.aaa.json", "empreinte": "aaa", "octets": 10},
                "evil": {"chemin": "../../etc/passwd", "empreinte": "x"},
                "broken": {"empreinte": "x"}
            }
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn the_manifest_lists_its_books_and_plan() {
        let manifest = parse_manifest(&manifest_json(4)).expect("manifest");
        assert_eq!(
            manifest.books.len(),
            1,
            "unsafe and incomplete entries are skipped"
        );
        assert_eq!(manifest.books[0].path, "livres/bereshit.aaa.json");
        assert_eq!(manifest.books[0].fingerprint, "aaa");
        assert_eq!(manifest.plan_path.as_deref(), Some("plan.p1.json"));
    }

    #[test]
    fn an_unknown_contract_or_schema_is_refused() {
        assert!(parse_manifest(&manifest_json(5)).is_err());
        let wrong_schema = json!({"schema": 3, "contrat": 4, "livres": {}}).to_string();
        assert!(parse_manifest(wrong_schema.as_bytes()).is_err());
        assert!(parse_manifest(br#"{"livres":{}}"#).is_err());
    }

    #[test]
    fn nodes_flatten_into_styled_runs() {
        let nodes = json!([
            {"t": "text", "v": "Quand "},
            {"t": "translit", "translit": "bereshit", "hebrew": "בְּרֵאשִׁית"},
            {"t": "text", "v": " "},
            {"t": "gloss", "children": [
                {"t": "em", "children": [{"t": "text", "v": "be-"}]},
                {"t": "text", "v": " (dans)"},
                {"t": "gloss", "children": [{"t": "text", "v": " nested"}]}
            ]},
            {"t": "term", "v": "ʾElohim", "lemma": "ʾelohim"},
            {"t": "accentuation", "children": [{"t": "em", "children": [{"t": "text", "v": "tov"}]}]},
            {"t": "shem", "v": "ʿEden"},
            {"t": "reference", "v": "Deutéronome 32:11", "portee": {"t": "verset", "n": 11}},
            {"t": "heb", "v": "ראשׁ"},
            {"t": "break"},
            {"t": "future-node", "v": "kept words"},
            {"t": "future-wrapper", "children": [{"t": "text", "v": " and these"}]}
        ]);
        let runs = nodes_to_runs(nodes.as_array().expect("array"));
        let text = |text: &str, italic, strong, tone| PassageRun::Text {
            text: text.into(),
            italic,
            strong,
            tone,
        };
        assert_eq!(
            runs,
            vec![
                text("Quand ", false, false, RunTone::Plain),
                PassageRun::Hebrew {
                    transliteration: Some("bereshit".into()),
                    hebrew: "בְּרֵאשִׁית".into()
                },
                text(" ", false, false, RunTone::Plain),
                PassageRun::Gloss {
                    runs: vec![
                        text("be-", true, false, RunTone::Plain),
                        text(" (dans) nested", false, false, RunTone::Plain),
                    ]
                },
                text("ʾElohim", false, false, RunTone::Term),
                text("tov", true, true, RunTone::Plain),
                text("ʿEden", false, false, RunTone::Name),
                text("Deutéronome 32:11", false, false, RunTone::CrossReference),
                PassageRun::Hebrew {
                    transliteration: None,
                    hebrew: "ראשׁ".into()
                },
                PassageRun::LineBreak,
                text("kept words and these", false, false, RunTone::Plain),
            ]
        );
    }

    #[test]
    fn a_book_reads_its_units_and_verses_and_tolerates_missing_fields() {
        let book = json!({
            "id": "bereshit",
            "title": "Bereshit",
            "french": "Genèse",
            "chapters": [
                {"id": "bereshit-1", "n": 1, "title": "Bereshit 1", "blocks": [
                    {"t": "heading", "level": 2, "nodes": [{"t": "text", "v": "Titre"}]},
                    {"t": "verses", "verses": [{"n": 1, "nodes": [{"t": "text", "v": "Un"}]}]},
                    {"t": "verses", "verses": [{"n": 2, "nodes": [{"t": "text", "v": "Deux"}]}, {"nodes": []}]}
                ]},
                {"id": "bereshit-2", "n": 2},
                {"n": 3}
            ]
        });
        let parsed = parse_book(book.to_string().as_bytes()).expect("book");
        assert_eq!(parsed.french.as_deref(), Some("Genèse"));
        assert_eq!(parsed.hebrew, None);
        assert_eq!(parsed.units.len(), 2, "a unit without an id is skipped");
        assert_eq!(
            parsed.units[0]
                .verses
                .iter()
                .map(|v| v.n)
                .collect::<Vec<_>>(),
            [1, 2]
        );
        assert!(parsed.units[1].verses.is_empty());
        assert_eq!(parsed.units[1].title, "bereshit-2");
    }

    #[test]
    fn the_plan_lists_books_in_order_with_their_units() {
        let plan = json!({"schema": 1, "corpora": [{"modes": [
            {"books": [{"id": "bereshit", "title": "Bereshit", "chapters": [
                {"id": "bereshit-1", "n": 1, "title": "Bereshit 1", "verseCount": 34},
                {"id": "bereshit-0-intro", "n": 0, "verseCount": 0}
            ]}],
             "groups": [{"books": [{"id": "chanokh", "chapters": []}]}]}
        ]}]});
        let books = parse_plan(plan.to_string().as_bytes()).expect("plan");
        assert_eq!(
            books.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
            ["bereshit", "chanokh"]
        );
        assert_eq!(
            books[0].units.len(),
            1,
            "an intro without verses is not quotable"
        );
        assert_eq!(books[0].units[0].verse_count, 34);
        assert!(parse_plan(b"not json").is_none());
    }

    #[test]
    fn manifest_paths_never_leave_the_corpus() {
        for bad in [
            "../x.json",
            "/etc/passwd",
            "livres//x.json",
            "a/../b",
            "",
            "livres/x y.json",
        ] {
            assert!(safe_relative_path(bad).is_none(), "{bad}");
        }
        assert!(safe_relative_path("livres/be-reshit.ca25.json").is_some());
    }

    #[test]
    fn readers_at_the_same_moment_do_not_take_each_others_files() {
        let dir = std::env::temp_dir().join(format!("ont-cache-{}", uuid::Uuid::new_v4()));
        let runtime = Box::leak(Box::new(tokio::runtime::Runtime::new().expect("a runtime")));
        let corpus = OntCorpus::new(CorpusRoot::Local(dir.clone()), &dir, runtime);
        let file = dir.join("livres/bereshit.aaa.json");
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..50 {
                        corpus.write_cache(&file, b"text").expect("written");
                    }
                });
            }
        });
        assert_eq!(fs::read(&file).expect("kept"), b"text");
        let left = fs::read_dir(dir.join("livres")).expect("folder").count();
        assert_eq!(left, 1, "no partial file stays behind");
        fs::remove_dir_all(dir).ok();
    }
}
