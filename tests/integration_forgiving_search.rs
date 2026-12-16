//! Search finds what the writer wrote however the reader types it: accents,
//! apostrophes, Hebrew transliteration marks, ligatures.

use pinkha::ffi::PinkhaApi;
use serde_json::json;

fn api_with(text: &str) -> (PinkhaApi, String) {
    let api = PinkhaApi::new(":memory:".to_string()).expect("api");
    let leaf = api.create_leaf("Journal".into()).expect("leaf");
    api.add_block(
        leaf.clone(),
        json!({"Text": [{"content": text, "styles": []}]}).to_string(),
    )
    .expect("block");
    (api, leaf)
}

#[test]
fn content_is_found_without_accents_or_apostrophes() {
    let (api, leaf) = api_with("Au lieu d’avoir peur, il a passé l’été à prier.");
    for typed in ["davoir", "d'avoir", "ete", "passe", "LETE"] {
        let hits = api.super_search(typed.into()).expect("search");
        assert!(
            hits.leaves_by_content.iter().any(|h| h.doc.id == leaf),
            "{typed:?} should find the leaf"
        );
    }
}

#[test]
fn the_snippet_keeps_the_writers_spelling() {
    let (api, _) = api_with("Au lieu d’avoir peur, il a passé l’été à prier.");
    let hits = api.super_search("ete".into()).expect("search");
    let snippet = &hits.leaves_by_content[0].snippet;
    assert!(snippet.contains("l’été"), "{snippet}");
}

#[test]
fn transliteration_and_ligatures() {
    let (api, leaf) = api_with("Le ḥesed de ʿolam, de tout cœur.");
    for typed in ["hesed", "olam", "coeur"] {
        let hits = api.super_search(typed.into()).expect("search");
        assert!(
            hits.leaves_by_content.iter().any(|h| h.doc.id == leaf),
            "{typed:?}"
        );
    }
}

#[test]
fn titles_are_forgiving_too_even_across_styled_runs() {
    let api = PinkhaApi::new(":memory:".to_string()).expect("api");
    let leaf = api.create_leaf("L’Été".into()).expect("leaf");
    let hits = api.super_search("lete".into()).expect("search");
    assert!(hits.leaves_by_title.iter().any(|m| m.id == leaf));
}
