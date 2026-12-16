//! « Apply to all leaves » (Customize Theme sheet), through the FFI: three
//! leaves customized three different ways all drop their own theme and
//! reader settings, so each one renders with the app-wide default — and a
//! leaf created afterwards starts on that default too.
//!
//! The default itself (theme + reader settings) is a per-device preference
//! the app keeps (`AppSettings`); what the library stores is only "this
//! leaf overrides it". So "every leaf equals the new default" reads, here,
//! as "no leaf overrides it any more".

use pinkha::ffi::PinkhaApi;
use serde_json::{Value, json};

fn api() -> PinkhaApi {
    PinkhaApi::new(":memory:".to_string()).expect("in-memory api")
}

fn leaf(api: &PinkhaApi, id: &str) -> Value {
    serde_json::from_str(&api.get_leaf_json(id.to_string()).expect("get")).expect("json")
}

fn follows_the_default(api: &PinkhaApi, id: &str) -> bool {
    let leaf = leaf(api, id);
    leaf["theme"].is_null() && leaf["reader_settings"].is_null()
}

fn settings(value: Value) -> Option<String> {
    Some(value.to_string())
}

#[test]
fn three_differently_customized_leaves_all_follow_the_default_afterwards() {
    let api = api();
    let calm = api.create_leaf("Calme, large".into()).expect("a");
    let bold = api.create_leaf("Grasse, serrée".into()).expect("b");
    let themed = api.create_leaf("Thème seul".into()).expect("c");

    api.update_leaf_theme(calm.clone(), Some("calme".into()))
        .expect("theme");
    api.update_leaf_reader_settings(
        calm.clone(),
        settings(json!({"font_scale": 1.4, "line_spacing": 2.0, "custom_layout_enabled": true})),
    )
    .expect("settings");
    api.update_leaf_reader_settings(
        bold.clone(),
        settings(json!({"bold": true, "paragraph_spacing": 0.0, "font_family": "Georgia"})),
    )
    .expect("settings");
    api.update_leaf_theme(themed.clone(), Some("tranquille".into()))
        .expect("theme");
    for id in [&calm, &bold, &themed] {
        assert!(!follows_the_default(&api, id), "{id} was not customized");
    }

    assert_eq!(api.reset_all_leaf_rendering().expect("apply"), 3);

    for id in [&calm, &bold, &themed] {
        assert!(follows_the_default(&api, id), "{id} kept an override");
    }
    let fresh = api.create_leaf("Nouvelle".into()).expect("new");
    assert!(
        follows_the_default(&api, &fresh),
        "a new leaf starts on the default"
    );
}

#[test]
fn an_edit_after_the_reset_does_not_bring_an_override_back() {
    // `save()` serialises the blob: a reset that cleared only the reader
    // settings column, or forgot the theme in the blob, would be undone here.
    let api = api();
    let id = api.create_leaf("Leaf".into()).expect("leaf");
    api.update_leaf_theme(id.clone(), Some("papier".into()))
        .expect("theme");
    api.update_leaf_reader_settings(id.clone(), settings(json!({"font_scale": 1.2})))
        .expect("settings");
    api.reset_all_leaf_rendering().expect("apply");

    api.update_leaf_title(id.clone(), "Renamed".into())
        .expect("rename → save()");

    assert!(follows_the_default(&api, &id));
    assert_eq!(api.reset_all_leaf_rendering().expect("again"), 0);
}

#[test]
fn the_reset_keeps_everything_that_is_not_rendering() {
    let api = api();
    let id = api.create_leaf("Gardée".into()).expect("leaf");
    api.update_leaf_title(id.clone(), "Gardée, titre".into())
        .expect("title");
    api.update_leaf_theme(id.clone(), Some("calme".into()))
        .expect("theme");
    let before = leaf(&api, &id);

    api.reset_all_leaf_rendering().expect("apply");

    let after = leaf(&api, &id);
    for key in ["title", "blocks", "icon", "created_at", "locked"] {
        assert_eq!(after[key], before[key], "{key} changed");
    }
}
