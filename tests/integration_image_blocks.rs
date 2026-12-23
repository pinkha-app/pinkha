//! Image blocks: stored as a file name, searchable by caption, readable as
//! text.

use pinkha::ffi::PinkhaApi;
use serde_json::{Value, json};

fn api() -> PinkhaApi {
    PinkhaApi::new(":memory:".to_string()).expect("in-memory api")
}

fn image(file: &str, caption: &str) -> String {
    json!({"Image": {"file": file, "caption": [{"content": caption, "styles": []}], "width": "Medium"}})
        .to_string()
}

#[test]
fn an_image_block_persists_its_file_caption_and_width() {
    let api = api();
    let leaf = api.create_leaf("Trip".into()).expect("leaf");
    api.add_block(leaf.clone(), image("4f2a.heic", "Sunset over Lisbon"))
        .expect("image");

    let stored: Value = serde_json::from_str(&api.get_leaf_json(leaf).expect("get")).expect("json");
    let block = &stored["blocks"][0]["content"]["Image"];
    assert_eq!(block["file"], "4f2a.heic");
    assert_eq!(block["width"], "Medium");
    assert_eq!(block["caption"][0]["content"], "Sunset over Lisbon");
}

#[test]
fn a_free_width_persists_beside_the_nearest_step() {
    let api = api();
    let leaf = api.create_leaf("Trip".into()).expect("leaf");
    let content =
        json!({"Image": {"file": "a.png", "caption": [], "width": "Medium", "pixels": 400}});
    api.add_block(leaf.clone(), content.to_string())
        .expect("image");

    let stored: Value = serde_json::from_str(&api.get_leaf_json(leaf).expect("get")).expect("json");
    assert_eq!(stored["blocks"][0]["content"], content);
}

#[test]
fn a_caption_is_found_by_search() {
    let api = api();
    let leaf = api.create_leaf("Trip".into()).expect("leaf");
    api.add_block(leaf.clone(), image("a.jpg", "Sunset over Lisbon"))
        .expect("image");

    let hits = api.super_search("lisbon".into()).expect("search");
    assert!(hits.leaves_by_content.iter().any(|h| h.doc.id == leaf));
}

#[test]
fn markdown_shows_the_caption_in_place_of_the_image() {
    let api = api();
    let leaf = api.create_leaf("Trip".into()).expect("leaf");
    api.add_block(leaf.clone(), image("a.jpg", "Sunset"))
        .expect("image");
    api.add_block(
        leaf.clone(),
        json!({"Image": {"file": "b.jpg"}}).to_string(),
    )
    .expect("bare image");

    let md = api.export_leaf_markdown(leaf).expect("markdown");
    assert!(md.contains("🖼 Sunset"), "{md}");
    assert!(
        md.contains("🖼 Image"),
        "an image without caption still shows: {md}"
    );
    assert!(
        !md.contains("a.jpg"),
        "a local file name means nothing elsewhere"
    );
}
