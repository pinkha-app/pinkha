//! Verse blocks of the ONT Bible, end to end against a corpus laid out in a
//! temporary folder exactly like `https://ontbible.com/corpus/`. No network.

use std::fs;
use std::path::PathBuf;

use pinkha::ffi::PinkhaApi;
use pinkha::infrastructure::ont_corpus::{CorpusRoot, OntCorpus};
use serde_json::{Value, json};

fn runtime() -> &'static tokio::runtime::Runtime {
    // A local corpus never touches it; `OntCorpus` only needs one to exist.
    Box::leak(Box::new(
        tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime"),
    ))
}

struct Corpus {
    dir: PathBuf,
    root: PathBuf,
    cache: PathBuf,
}

impl Drop for Corpus {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Corpus {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("pinkha_verses_{}", uuid::Uuid::new_v4()));
        let root = dir.join("corpus");
        let cache = dir.join("cache");
        fs::create_dir_all(root.join("livres")).expect("livres");
        let corpus = Self { dir, root, cache };
        corpus.publish("aaa", "Quand", 4);
        corpus
    }

    /// Writes a manifest and a book, as the ONT site would after a vault
    /// change.
    fn publish(&self, fingerprint: &str, first_word: &str, contract: u64) {
        let book_path = format!("livres/bereshit.{fingerprint}.json");
        let book = json!({
            "id": "bereshit", "title": "Bereshit", "french": "Genèse", "hebrew": "בְּרֵאשִׁית",
            "chapters": [{
                "id": "bereshit-1", "n": 1, "title": "Bereshit 1",
                "blocks": [{"t": "verses", "verses": [
                    {"n": 1, "nodes": [
                        {"t": "text", "v": format!("{first_word} ")},
                        {"t": "translit", "translit": "bereshit", "hebrew": "בְּרֵאשִׁית"},
                        {"t": "gloss", "children": [{"t": "text", "v": "sans article"}]}
                    ]},
                    {"n": 2, "nodes": [{"t": "term", "v": "ʾeretz"}, {"t": "text", "v": " existait"}]},
                    {"n": 3, "nodes": [{"t": "text", "v": "Lumière"}]}
                ]}]
            }]
        });
        fs::write(self.root.join(&book_path), book.to_string()).expect("book");
        let manifest = json!({
            "schema": 2, "contrat": contract,
            "livres": {"bereshit": {"chemin": book_path, "empreinte": fingerprint, "octets": 1}}
        });
        fs::write(self.root.join("manifeste.json"), manifest.to_string()).expect("manifest");
    }

    fn source(&self) -> OntCorpus {
        OntCorpus::new(CorpusRoot::Local(self.root.clone()), &self.cache, runtime())
    }

    fn offline_source(&self) -> OntCorpus {
        OntCorpus::new(
            CorpusRoot::Local(self.root.join("unreachable")),
            &self.cache,
            runtime(),
        )
    }
}

fn api() -> PinkhaApi {
    PinkhaApi::new(":memory:".to_string()).expect("in-memory api")
}

fn verse_of(api: &PinkhaApi, leaf: &str) -> Value {
    let stored: Value =
        serde_json::from_str(&api.get_leaf_json(leaf.to_string()).expect("get")).expect("json");
    stored["blocks"][0]["content"]["Verse"].clone()
}

fn first_text(verse: &Value) -> String {
    verse["passage"]["verses"][0]["runs"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn insert(api: &PinkhaApi, corpus: &Corpus, reference: &str) -> String {
    let leaf = api.create_leaf("Notes".into()).expect("leaf");
    let content = api
        .ont_verse_block_from(reference.into(), &corpus.source())
        .expect("verse block");
    api.add_block(leaf.clone(), content).expect("add");
    leaf
}

#[test]
fn a_verse_block_keeps_its_reference_and_text() {
    let corpus = Corpus::new();
    let api = api();
    let leaf = insert(&api, &corpus, "bereshit/bereshit-1?v=1-2");

    let verse = verse_of(&api, &leaf);
    assert_eq!(verse["reference"], "bereshit/bereshit-1?v=1-2");
    assert_eq!(verse["passage"]["fingerprint"], "aaa");
    assert_eq!(verse["passage"]["verses"].as_array().map(Vec::len), Some(2));
    assert_eq!(verse["passage"]["verses"][0]["runs"][1]["hebrew"], "בְּרֵאשִׁית");
    assert_eq!(
        verse["passage"]["verses"][0]["runs"][2]["kind"], "Gloss",
        "glosses are kept, for the tap that opens them"
    );
}

#[test]
fn verse_text_is_found_by_search_but_glosses_are_not() {
    let corpus = Corpus::new();
    let api = api();
    let leaf = insert(&api, &corpus, "bereshit/bereshit-1?v=1-2");

    let hits = api.super_search("existait".into()).expect("search");
    assert!(hits.leaves_by_content.iter().any(|h| h.doc.id == leaf));
    let hidden = api.super_search("sans article".into()).expect("search");
    assert!(!hidden.leaves_by_content.iter().any(|h| h.doc.id == leaf));
}

#[test]
fn markdown_quotes_the_verse_with_its_source_and_link() {
    let corpus = Corpus::new();
    let api = api();
    let leaf = insert(&api, &corpus, "bereshit/bereshit-1?v=1-2");

    let md = api.export_leaf_markdown(leaf).expect("markdown");
    assert!(md.contains("> 1 Quand (bereshit / בְּרֵאשִׁית)"), "{md}");
    assert!(
        md.contains("— Bereshit 1:1-2, La Bible ONT · https://ontbible.com/fr/lire/bereshit/bereshit-1?v=1-2"),
        "{md}"
    );
}

#[test]
fn a_new_publication_refreshes_the_block_and_an_unchanged_one_does_not() {
    let corpus = Corpus::new();
    let api = api();
    let leaf = insert(&api, &corpus, "bereshit/bereshit-1?v=1");

    let nothing: Value = serde_json::from_str(
        &api.refresh_leaf_verses_from(leaf.clone(), &corpus.source())
            .expect("refresh"),
    )
    .expect("json");
    assert_eq!(nothing, json!([]), "same fingerprint, nothing to do");

    corpus.publish("bbb", "Lorsque", 4);
    let changed: Value = serde_json::from_str(
        &api.refresh_leaf_verses_from(leaf.clone(), &corpus.source())
            .expect("refresh"),
    )
    .expect("json");
    assert_eq!(changed.as_array().map(Vec::len), Some(1));
    assert_eq!(
        changed[0]["content"]["Verse"]["passage"]["fingerprint"],
        "bbb"
    );

    let verse = verse_of(&api, &leaf);
    assert_eq!(first_text(&verse), "Lorsque ");
    assert_eq!(verse["reference"], "bereshit/bereshit-1?v=1");
}

#[test]
fn an_unknown_contract_keeps_the_last_text_and_the_cache() {
    let corpus = Corpus::new();
    let api = api();
    let leaf = insert(&api, &corpus, "bereshit/bereshit-1?v=1");
    let cached = fs::read(corpus.cache.join("manifeste.json")).expect("cached manifest");

    corpus.publish("ccc", "Autre", 5);
    assert!(
        api.refresh_leaf_verses_from(leaf.clone(), &corpus.source())
            .is_err()
    );
    assert_eq!(first_text(&verse_of(&api, &leaf)), "Quand ");
    assert_eq!(
        fs::read(corpus.cache.join("manifeste.json")).expect("still cached"),
        cached,
        "a manifest this version cannot read never replaces one it can"
    );
}

#[test]
fn offline_the_last_corpus_seen_still_serves() {
    let corpus = Corpus::new();
    let api = api();
    insert(&api, &corpus, "bereshit/bereshit-1?v=1");

    let offline = corpus.offline_source();
    let catalog: Value = serde_json::from_str(
        &api.ont_verse_catalog_from(&offline)
            .expect("catalog offline"),
    )
    .expect("json");
    assert_eq!(catalog[0]["id"], "bereshit");
    assert_eq!(catalog[0]["units"][0]["verse_count"], 3);
    assert!(
        api.ont_verse_block_from("bereshit/bereshit-1?v=3".into(), &offline)
            .is_ok()
    );
}

#[test]
fn a_block_whose_passage_disappeared_keeps_its_text() {
    let corpus = Corpus::new();
    let api = api();
    let leaf = insert(&api, &corpus, "bereshit/bereshit-1?v=3");

    // The unit loses verse 3 in the next publication.
    let book_path = "livres/bereshit.ddd.json";
    let book = json!({"id": "bereshit", "title": "Bereshit", "chapters": [
        {"id": "bereshit-1", "n": 1, "blocks": [{"t": "verses", "verses": [{"n": 1, "nodes": []}]}]}
    ]});
    fs::write(corpus.root.join(book_path), book.to_string()).expect("book");
    let manifest = json!({"schema": 2, "contrat": 4,
        "livres": {"bereshit": {"chemin": book_path, "empreinte": "ddd"}}});
    fs::write(corpus.root.join("manifeste.json"), manifest.to_string()).expect("manifest");

    let changed = api
        .refresh_leaf_verses_from(leaf.clone(), &corpus.source())
        .expect("refresh");
    assert_eq!(changed, "[]");
    assert_eq!(first_text(&verse_of(&api, &leaf)), "Lumière");
}

#[test]
fn the_cache_keeps_one_version_per_book() {
    let corpus = Corpus::new();
    let api = api();
    let leaf = insert(&api, &corpus, "bereshit/bereshit-1?v=1");
    corpus.publish("eee", "Puis", 4);
    api.refresh_leaf_verses_from(leaf, &corpus.source())
        .expect("refresh");

    let files: Vec<String> = fs::read_dir(corpus.cache.join("livres"))
        .expect("cache")
        .flatten()
        .map(|f| f.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files, ["bereshit.eee.json"]);
}

#[test]
fn the_web_link_is_the_ont_share_form() {
    let api = api();
    assert_eq!(
        api.ont_verse_web_url("bereshit/bereshit-1?v=1-3".into())
            .expect("url"),
        "https://ontbible.com/fr/lire/bereshit/bereshit-1?v=1-3"
    );
    assert!(api.ont_verse_web_url("bereshit".into()).is_err());
}

/// Against the live corpus. Not run by default (network); run it by hand
/// after the ONT announces a change to `/corpus/`:
/// `cargo test --test integration_verse_blocks -- --ignored`.
#[test]
#[ignore = "reaches ontbible.com"]
fn the_live_corpus_reads() {
    let cache = std::env::temp_dir().join(format!("pinkha_live_corpus_{}", uuid::Uuid::new_v4()));
    let api = api();
    let source = OntCorpus::new(
        CorpusRoot::Remote(pinkha::infrastructure::ont_corpus::ONT_CORPUS_ROOT.to_string()),
        &cache,
        Box::leak(Box::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("runtime"),
        )),
    );
    let catalog: Value =
        serde_json::from_str(&api.ont_verse_catalog_from(&source).expect("catalog")).expect("json");
    let first_book = &catalog[0];
    let first_unit = &first_book["units"][0];
    let reference = format!(
        "{}/{}?v=1-3",
        first_book["id"].as_str().expect("book id"),
        first_unit["id"].as_str().expect("unit id")
    );
    let block: Value = serde_json::from_str(
        &api.ont_verse_block_from(reference.clone(), &source)
            .expect("verse block"),
    )
    .expect("json");
    let passage = &block["Verse"]["passage"];
    assert_eq!(
        passage["verses"].as_array().map(Vec::len),
        Some(3),
        "{reference}"
    );
    println!(
        "{reference}: {}",
        serde_json::to_string_pretty(passage).unwrap_or_default()
    );
    let _ = fs::remove_dir_all(cache);
}
