//! Tags, from the text and from the `tags` property, through both stores.

use pinkha::PinkhaApi;

fn names(api: &PinkhaApi) -> Vec<(String, u32)> {
    api.list_tags()
        .unwrap()
        .into_iter()
        // Spelt as the first leaf met has it, whichever that is.
        .map(|tag| (tag.name.to_lowercase(), tag.leaves))
        .collect()
}

fn titles(leaves: Vec<pinkha::LeafMetaFfi>) -> Vec<String> {
    let mut titles: Vec<String> = leaves.into_iter().map(|leaf| leaf.title_plain).collect();
    titles.sort();
    titles
}

fn text_block(text: &str) -> String {
    serde_json::json!({"Text": [{"content": text, "styles": []}]}).to_string()
}

#[test]
fn a_tag_leads_to_every_leaf_that_has_it() {
    let dir = std::env::temp_dir().join(format!("pinkha-tags-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("pinkha.db");
    let api = PinkhaApi::new(path.to_string_lossy().into_owned()).unwrap();
    for (title, text) in [
        ("One", "about #work/notes and #idea"),
        ("Two", "#Work, again"),
        ("Three", "nothing: # 1, #1984, a#b"),
    ] {
        let id = api.create_leaf(title.into()).unwrap();
        api.add_block(id, text_block(text)).unwrap();
    }
    assert_eq!(
        names(&api),
        [
            ("idea".to_string(), 1),
            ("work".to_string(), 2),
            ("work/notes".to_string(), 1)
        ]
    );
    assert_eq!(
        titles(api.leaves_with_tag("#WORK".into()).unwrap()),
        ["One", "Two"]
    );
    let found = api.super_search("#work/n".into()).unwrap();
    assert_eq!(titles(found.leaves_by_title), Vec::<String>::new());
    assert_eq!(found.tags.len(), 1, "but the tag being typed is offered");
    let found = api.super_search("idea".into()).unwrap();
    assert_eq!(found.tags[0].name, "idea");
    assert_eq!(found.leaves_by_content.len(), 1);
}

#[test]
fn places_are_counted_as_uikit_counts() {
    let found = pinkha::tags_in_text("🌱 #a".into());
    assert_eq!((found[0].start, found[0].length), (3, 2));
}
