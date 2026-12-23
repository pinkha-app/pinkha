//! "Apply to all leaves": every leaf drops its own reader settings and
//! follows the app-wide default again.

use pinkha::ffi::PinkhaApi;
use serde_json::{Value, json};

fn api() -> PinkhaApi {
    PinkhaApi::new(":memory:".to_string()).expect("in-memory api")
}

fn settings(line_spacing: f64) -> String {
    json!({"font_scale": 1.2, "line_spacing": line_spacing, "custom_layout_enabled": true})
        .to_string()
}

fn reader_settings(api: &PinkhaApi, id: &str) -> Value {
    let leaf: Value =
        serde_json::from_str(&api.get_leaf_json(id.to_string()).expect("get")).expect("json");
    leaf["reader_settings"].clone()
}

#[test]
fn resetting_clears_every_customized_leaf_and_counts_them() {
    let api = api();
    let a = api.create_leaf("A".into()).expect("a");
    let b = api.create_leaf("B".into()).expect("b");
    let plain = api.create_leaf("Never customized".into()).expect("c");
    api.update_leaf_reader_settings(a.clone(), Some(settings(2.0)))
        .expect("a settings");
    api.update_leaf_reader_settings(b.clone(), Some(settings(1.8)))
        .expect("b settings");

    assert_eq!(
        api.reset_all_reader_settings().expect("reset"),
        2,
        "only the customized leaves count"
    );

    for id in [&a, &b, &plain] {
        assert!(
            reader_settings(&api, id).is_null(),
            "leaf {id} still has its own settings"
        );
    }
}

#[test]
fn a_later_save_does_not_bring_the_old_settings_back() {
    // The column and the JSON blob must both be cleared: `save()` writes
    // from the blob, so a column-only reset would be undone by the next edit.
    let api = api();
    let id = api.create_leaf("Leaf".into()).expect("leaf");
    api.update_leaf_reader_settings(id.clone(), Some(settings(2.2)))
        .expect("settings");
    api.reset_all_reader_settings().expect("reset");

    api.update_leaf_title(id.clone(), "Renamed".into())
        .expect("rename → save()");

    assert!(reader_settings(&api, &id).is_null());
}

#[test]
fn resetting_twice_finds_nothing_the_second_time() {
    let api = api();
    let id = api.create_leaf("Leaf".into()).expect("leaf");
    api.update_leaf_reader_settings(id, Some(settings(2.0)))
        .expect("settings");
    assert_eq!(api.reset_all_reader_settings().expect("first"), 1);
    assert_eq!(api.reset_all_reader_settings().expect("second"), 0);
}
