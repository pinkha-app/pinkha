//! Sharing a leaf: a `.pinkha` file exported by one library and opened by
//! another arrives as a fresh, self-contained copy.

use std::fs;
use std::path::{Path, PathBuf};

use pinkha::ffi::{PinkhaApi, PinkhaError};
use serde_json::{Value, json};
use uuid::Uuid;

fn api() -> PinkhaApi {
    PinkhaApi::new(":memory:".to_string()).expect("create in-memory api")
}

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pinkha-share-{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

fn text(s: &str) -> String {
    json!({"Text": [{"content": s, "styles": []}]}).to_string()
}

fn link(s: &str, url: &str) -> String {
    json!({"Text": [{"content": s, "styles": [{"Link": url}]}]}).to_string()
}

fn leaf(api: &PinkhaApi, id: &str) -> Value {
    serde_json::from_str(&api.get_leaf_json(id.to_string()).expect("get leaf")).expect("leaf json")
}

fn path(p: &Path) -> String {
    p.to_str().expect("utf-8 path").to_string()
}

/// A root with a cover, a sub-page reached by a page block and by a link,
/// and a link to a leaf that is NOT part of the share.
struct Sender {
    api: PinkhaApi,
    root: String,
    child: String,
    outsider: String,
    covers: PathBuf,
}

fn sender() -> Sender {
    let api = api();
    let covers = scratch();
    let root = api.create_leaf("Recipe book".into()).expect("root");
    let child = api.create_leaf("Tarte tatin".into()).expect("child");
    let outsider = api.create_leaf("Private diary".into()).expect("outsider");
    api.update_leaf_parent(child.clone(), Some(root.clone()))
        .expect("parent");
    api.add_block(root.clone(), text("Family recipes"))
        .expect("text");
    api.add_block(root.clone(), json!({"Leaf": {"id": child}}).to_string())
        .expect("page block");
    api.add_block(
        root.clone(),
        link("see the tart", &format!("pinkha://leaf/{child}")),
    )
    .expect("link in");
    api.add_block(
        root.clone(),
        link("my diary", &format!("pinkha://leaf/{outsider}")),
    )
    .expect("link out");
    api.add_block(child.clone(), text("Caramelise the apples"))
        .expect("child text");
    fs::write(covers.join("abc.png"), b"PNG-BYTES").expect("cover file");
    api.update_leaf_cover(root.clone(), Some("abc.png".into()))
        .expect("cover");
    Sender {
        api,
        root,
        child,
        outsider,
        covers,
    }
}

fn share(s: &Sender) -> PathBuf {
    let file = scratch().join("Recipe book.pinkha");
    s.api
        .export_leaf_bundle(
            s.root.clone(),
            path(&file),
            path(&s.covers),
            path(&s.covers),
        )
        .expect("export");
    file
}

#[test]
fn a_shared_leaf_arrives_as_a_fresh_copy_with_its_sub_page() {
    let s = sender();
    let file = share(&s);

    let recipient = api();
    let covers = scratch();
    let new_root = recipient
        .import_leaf_bundle(path(&file), path(&covers), path(&covers))
        .expect("import");

    assert_ne!(new_root, s.root, "ids are drawn anew");
    let root = leaf(&recipient, &new_root);
    assert_eq!(root["title"][0]["content"], "Recipe book");
    assert!(
        root["parent_leaf_id"].is_null(),
        "the copy lands at the root"
    );

    let children = recipient
        .list_child_leaves(new_root.clone())
        .expect("children");
    assert_eq!(children.len(), 1, "the sub-page travelled");
    let new_child = &children[0].id;
    assert_ne!(new_child, &s.child);
    let child = leaf(&recipient, new_child);
    assert_eq!(
        child["blocks"][0]["content"]["Text"][0]["content"],
        "Caramelise the apples"
    );

    let blocks = root["blocks"].as_array().expect("blocks");
    assert_eq!(
        blocks[1]["content"]["Leaf"]["id"],
        json!(new_child),
        "page block points at the copy"
    );
    assert_eq!(
        blocks[2]["content"]["Text"][0]["styles"][0]["Link"],
        json!(format!("pinkha://leaf/{new_child}")),
        "an internal link follows the copy"
    );
    assert_eq!(
        blocks[3]["content"]["Text"][0]["styles"],
        json!([]),
        "a link outside the share becomes plain text"
    );
    assert_eq!(blocks[3]["content"]["Text"][0]["content"], "my diary");
    assert!(
        !serde_json::to_string(&root)
            .expect("json")
            .contains(&s.outsider)
    );
}

#[test]
fn the_cover_travels_under_a_new_name() {
    let s = sender();
    let file = share(&s);

    let recipient = api();
    let covers = scratch();
    let new_root = recipient
        .import_leaf_bundle(path(&file), path(&covers), path(&covers))
        .expect("import");

    let cover = leaf(&recipient, &new_root)["cover"]
        .as_str()
        .expect("cover")
        .to_string();
    assert_ne!(
        cover, "abc.png",
        "a received file never reuses a local name"
    );
    assert!(cover.ends_with(".png"));
    assert_eq!(
        fs::read(covers.join(&cover)).expect("cover saved"),
        b"PNG-BYTES"
    );
}

#[test]
fn opening_ones_own_file_makes_a_second_copy_not_a_merge() {
    let s = sender();
    let file = share(&s);
    let copy = s
        .api
        .import_leaf_bundle(path(&file), path(&s.covers), path(&s.covers))
        .expect("import");
    assert_ne!(copy, s.root);
    assert_eq!(
        leaf(&s.api, &s.root)["title"][0]["content"],
        "Recipe book",
        "original untouched"
    );
    let roots = s.api.list_root_leaves().expect("roots");
    assert_eq!(
        roots
            .iter()
            .filter(|m| m.title_plain == "Recipe book")
            .count(),
        2
    );
}

#[test]
fn a_file_that_is_not_a_leaf_is_refused_and_writes_nothing() {
    let recipient = api();
    let dir = scratch();
    let bad = dir.join("x.pinkha");

    fs::write(&bad, b"not json at all").expect("write");
    assert!(matches!(
        recipient.import_leaf_bundle(path(&bad), path(&dir), path(&dir)),
        Err(PinkhaError::InvalidOperation { .. })
    ));

    let future =
        json!({"format": "app.pinkha.leaf", "version": 99, "root": Uuid::new_v4(), "leaves": []});
    fs::write(&bad, future.to_string()).expect("write");
    let err = recipient
        .import_leaf_bundle(path(&bad), path(&dir), path(&dir))
        .expect_err("newer file");
    assert!(format!("{err:?}").contains("newer Pinkha"));

    let other =
        json!({"format": "something.else", "version": 1, "root": Uuid::new_v4(), "leaves": []});
    fs::write(&bad, other.to_string()).expect("write");
    assert!(
        recipient
            .import_leaf_bundle(path(&bad), path(&dir), path(&dir))
            .is_err()
    );

    assert!(
        recipient.list_root_leaves().expect("roots").is_empty(),
        "nothing was imported"
    );
}

#[test]
fn markdown_keeps_the_words_and_drops_internal_targets() {
    let s = sender();
    let md = s
        .api
        .export_leaf_markdown(s.root.clone())
        .expect("markdown");
    assert!(md.starts_with("# Recipe book\n"));
    assert!(md.contains("Family recipes"));
    assert!(
        md.contains("→ Tarte tatin"),
        "a sub-page appears by its title: {md}"
    );
    assert!(md.contains("see the tart"));
    assert!(
        !md.contains("pinkha://"),
        "internal links mean nothing outside Pinkha"
    );
}

#[test]
fn an_image_travels_with_the_leaf_under_a_new_name() {
    let sender_api = api();
    let images = scratch();
    let trip = sender_api.create_leaf("Trip".into()).expect("leaf");
    fs::write(images.join("photo.heic"), b"HEIC-ORIGINAL").expect("image file");
    sender_api.add_block(
        trip.clone(),
        json!({"Image": {"file": "photo.heic", "caption": [{"content": "Lisbon", "styles": []}], "width": "Small", "pixels": 300}})
            .to_string(),
    )
    .expect("image block");

    let file = scratch().join("Trip.pinkha");
    sender_api
        .export_leaf_bundle(trip, path(&file), path(&scratch()), path(&images))
        .expect("export");
    let bundle: Value = serde_json::from_slice(&fs::read(&file).expect("read")).expect("json");
    assert_eq!(bundle["version"], 2, "a bundle with images says so");

    let recipient = api();
    let their_images = scratch();
    let copy = recipient
        .import_leaf_bundle(path(&file), path(&scratch()), path(&their_images))
        .expect("import");
    let block = &leaf(&recipient, &copy)["blocks"][0]["content"]["Image"];
    let saved = block["file"].as_str().expect("file").to_string();
    assert_ne!(saved, "photo.heic", "never reuses a local name");
    assert!(saved.ends_with(".heic"));
    assert_eq!(
        fs::read(their_images.join(&saved)).expect("saved"),
        b"HEIC-ORIGINAL"
    );
    assert_eq!(block["width"], "Small");
    assert_eq!(block["pixels"], 300, "a free width travels too");
    assert_eq!(block["caption"][0]["content"], "Lisbon");
}

#[test]
fn a_bundle_without_images_stays_readable_by_older_versions() {
    let s = sender();
    let file = share(&s);
    let bundle: Value = serde_json::from_slice(&fs::read(&file).expect("read")).expect("json");
    assert_eq!(bundle["version"], 1);
}

#[test]
fn inline_code_travels_and_asks_for_an_app_that_reads_it() {
    let sender_api = api();
    let note = sender_api.create_leaf("Notes".into()).expect("leaf");
    let content = json!({"Text": [{"content": "cargo *test*", "styles": ["Code"]}]});
    sender_api
        .add_block(note.clone(), content.to_string())
        .expect("block");
    let file = scratch().join("Notes.pinkha");
    sender_api
        .export_leaf_bundle(
            note.clone(),
            path(&file),
            path(&scratch()),
            path(&scratch()),
        )
        .expect("export");
    let bundle: Value = serde_json::from_slice(&fs::read(&file).expect("read")).expect("json");
    assert_eq!(bundle["version"], 3);

    let recipient = api();
    let copy = recipient
        .import_leaf_bundle(path(&file), path(&scratch()), path(&scratch()))
        .expect("import");
    assert_eq!(leaf(&recipient, &copy)["blocks"][0]["content"], content);
    let markdown = sender_api.export_leaf_markdown(note).expect("markdown");
    assert!(markdown.contains("`cargo *test*`"), "{markdown}");
}

#[test]
fn formulas_travel_are_found_and_are_shared_as_they_are_written() {
    let sender_api = api();
    let note = sender_api.create_leaf("Notes".into()).expect("leaf");
    let text = json!({"Text": [
        {"content": "So ", "styles": []},
        {"content": "\\sin^2 x", "styles": ["Math"]},
    ]});
    let block = json!({"Math": {"tex": "\\frac{a}{b}\n= c"}});
    for content in [&text, &block] {
        sender_api
            .add_block(note.clone(), content.to_string())
            .expect("block");
    }
    let file = scratch().join("Notes.pinkha");
    sender_api
        .export_leaf_bundle(
            note.clone(),
            path(&file),
            path(&scratch()),
            path(&scratch()),
        )
        .expect("export");
    let bundle: Value = serde_json::from_slice(&fs::read(&file).expect("read")).expect("json");
    assert_eq!(bundle["version"], 9);

    let recipient = api();
    let copy = recipient
        .import_leaf_bundle(path(&file), path(&scratch()), path(&scratch()))
        .expect("import");
    let blocks = &leaf(&recipient, &copy)["blocks"];
    assert_eq!(blocks[0]["content"], text);
    assert_eq!(blocks[1]["content"], block);
    for source in ["sin^2", "frac{a}"] {
        let hits = recipient.search_in_blocks(source.into()).expect("search");
        assert_eq!(hits.len(), 1, "{source}");
    }
    let markdown = sender_api.export_leaf_markdown(note).expect("markdown");
    assert!(markdown.contains("So $\\sin^2 x$"), "{markdown}");
    assert!(markdown.contains("$$\n\\frac{a}{b}\n= c\n$$"), "{markdown}");
}

/// A skin-toned icon (one person, and a ZWJ pair with a tone on each
/// person) survives SQLite, the `.pinkha` file and the import, byte for byte.
#[test]
fn a_skin_toned_icon_survives_storage_and_sharing() {
    let icons = [
        "\u{1F44B}\u{1F3FD}",
        "\u{1F9D1}\u{1F3FD}\u{200D}\u{1F91D}\u{200D}\u{1F9D1}\u{1F3FD}",
    ];
    for icon in icons {
        let s = sender();
        s.api
            .update_leaf_icon(s.root.clone(), Some(icon.to_string()))
            .expect("icon");
        assert_eq!(leaf(&s.api, &s.root)["icon"], json!(icon), "SQLite blob");
        assert_eq!(
            s.api
                .get_leaf_meta(s.root.clone())
                .expect("meta")
                .icon
                .as_deref(),
            Some(icon),
            "SQLite indexed column"
        );

        let file = share(&s);
        let recipient = api();
        let covers = scratch();
        let copy = recipient
            .import_leaf_bundle(path(&file), path(&covers), path(&covers))
            .expect("import");
        assert_eq!(leaf(&recipient, &copy)["icon"], json!(icon), ".pinkha");
    }
}

#[test]
fn a_comment_never_leaves_the_library() {
    let sender_api = api();
    let note = sender_api.create_leaf("Notes".into()).expect("leaf");
    for content in [
        json!({"Text": [
            {"content": "Said", "styles": []},
            {"content": "SECRET", "styles": ["Comment"]},
            {"content": "aside", "styles": ["Note"]},
        ]}),
        json!({"Comment": {"text": "SECRET"}}),
        json!({"Raw": {"markdown": "<div>%%SECRET%%<!--SECRET--></div>"}}),
    ] {
        sender_api
            .add_block(note.clone(), content.to_string())
            .expect("block");
    }
    let file = scratch().join("Notes.pinkha");
    sender_api
        .export_leaf_bundle(
            note.clone(),
            path(&file),
            path(&scratch()),
            path(&scratch()),
        )
        .expect("export");
    let written = fs::read_to_string(&file).expect("read");
    assert!(!written.contains("SECRET"), "{written}");
    let bundle: Value = serde_json::from_str(&written).expect("json");
    assert_eq!(
        bundle["version"], 10,
        "the note asks for an app that reads it"
    );

    let markdown = sender_api
        .export_leaf_markdown(note.clone())
        .expect("markdown");
    assert_eq!(
        markdown,
        "# Notes\n\nSaid[^1]\n\n<div></div>\n\n[^1]: aside\n"
    );
    let hits = sender_api
        .search_in_blocks("SECRET".into())
        .expect("search");
    assert_eq!(hits.len(), 1, "their author still finds them");
}

#[test]
fn a_link_to_a_place_follows_the_copy() {
    let s = sender();
    let place = |id: &str, place: &str| format!("pinkha://leaf/{id}#{place}");
    s.api
        .add_block(
            s.root.clone(),
            link("dough", &place(&s.child, "The%20dough")),
        )
        .expect("link");
    s.api
        .add_block(
            s.root.clone(),
            json!({"Embed": {"url": place(&s.child, "%5Ep1")}}).to_string(),
        )
        .expect("embed");
    let file = share(&s);
    let bundle: Value = serde_json::from_slice(&fs::read(&file).expect("read")).expect("json");
    assert_eq!(bundle["version"], 11);

    let recipient = api();
    let dir = scratch();
    let root = recipient
        .import_leaf_bundle(path(&file), path(&dir), path(&dir))
        .expect("import");
    let child = &recipient.list_child_leaves(root.clone()).expect("child")[0].id;
    let copy = leaf(&recipient, &root);
    assert_eq!(
        copy["blocks"][4]["content"]["Text"][0]["styles"][0]["Link"],
        json!(place(child, "The%20dough"))
    );
    assert_eq!(
        copy["blocks"][5]["content"]["Embed"]["url"],
        json!(place(child, "%5Ep1"))
    );
}

#[test]
fn a_pdf_travels_with_its_name_and_never_over_another() {
    let sender = api();
    let id = sender.create_leaf("Papers".into()).expect("leaf");
    let files = scratch();
    fs::write(files.join("Report-1f3a9c02.pdf"), b"%PDF-1").expect("file");
    let pdf = json!({"Pdf": {"file": "Report-1f3a9c02.pdf", "page": 3}});
    sender.add_block(id.clone(), pdf.to_string()).expect("pdf");
    let shared = scratch().join("Papers.pinkha");
    sender
        .export_leaf_bundle(id.clone(), path(&shared), path(&files), path(&files))
        .expect("export");
    assert_eq!(
        sender.export_leaf_markdown(id).expect("text").trim_end(),
        "# Papers\n\n📄 Report"
    );

    let root = sender
        .import_leaf_bundle(path(&shared), path(&files), path(&files))
        .expect("import");
    let content = &leaf(&sender, &root)["blocks"][0]["content"]["Pdf"];
    let name = content["file"].as_str().expect("name");
    assert_eq!(content["page"], 3);
    assert_ne!(name, "Report-1f3a9c02.pdf");
    assert_eq!(pinkha::pdf_title(name.into()), "Report");
    assert_eq!(fs::read(files.join(name)).expect("bytes"), b"%PDF-1");
}

#[test]
fn a_video_travels_with_its_bytes_and_its_name() {
    let sender = api();
    let id = sender.create_leaf("Walk".into()).expect("leaf");
    let files = scratch();
    let bytes: Vec<u8> = (0..200_000_u32).map(|n| (n % 251) as u8).collect();
    fs::write(files.join("River-1f3a9c02.mov"), &bytes).expect("file");
    let video = json!({"Video": {"file": "River-1f3a9c02.mov", "width": "Medium"}});
    sender
        .add_block(id.clone(), video.to_string())
        .expect("video");
    let shared = scratch().join("Walk.pinkha");
    let left_out = sender
        .export_leaf_bundle(id.clone(), path(&shared), path(&files), path(&files))
        .expect("export");
    assert!(left_out.is_empty());
    let bundle: Value = serde_json::from_slice(&fs::read(&shared).expect("read")).expect("json");
    assert_eq!(bundle["version"], 12);
    assert_eq!(
        sender.export_leaf_markdown(id).expect("text").trim_end(),
        "# Walk\n\n🎬 River"
    );

    let root = sender
        .import_leaf_bundle(path(&shared), path(&files), path(&files))
        .expect("import");
    let content = &leaf(&sender, &root)["blocks"][0]["content"]["Video"];
    let name = content["file"].as_str().expect("name");
    assert_eq!(content["width"], "Medium");
    assert_ne!(name, "River-1f3a9c02.mov");
    assert_eq!(pinkha::video_title(name.into()), "River");
    assert_eq!(fs::read(files.join(name)).expect("bytes"), bytes);
}

#[test]
fn a_video_too_big_to_be_opened_again_stays_behind_and_is_named() {
    let sender = api();
    let id = sender.create_leaf("Walk".into()).expect("leaf");
    let files = scratch();
    // Sparse: it weighs nothing on the disk.
    fs::File::create(files.join("Film-1f3a9c02.mp4"))
        .and_then(|file| file.set_len(300 * 1024 * 1024))
        .expect("file");
    let video = json!({"Video": {"file": "Film-1f3a9c02.mp4", "width": "Full"}});
    sender
        .add_block(id.clone(), video.to_string())
        .expect("video");
    let shared = scratch().join("Walk.pinkha");
    let left_out = sender
        .export_leaf_bundle(id, path(&shared), path(&files), path(&files))
        .expect("export");
    assert_eq!(left_out, ["Film"]);
    assert!(fs::metadata(&shared).expect("file").len() < 100_000);
    let root = sender
        .import_leaf_bundle(path(&shared), path(&files), path(&files))
        .expect("the leaf still opens");
    assert!(leaf(&sender, &root)["blocks"][0]["content"]["Video"].is_object());
}

#[test]
fn a_section_is_read_from_another_leaf() {
    let api = api();
    let id = api.create_leaf("Bread".into()).expect("leaf");
    for (level, words) in [(1, "Dough"), (2, "Rest"), (1, "Oven")] {
        let heading =
            json!({"Heading": {"level": level, "text": [{"content": words, "styles": []}]}});
        api.add_block(id.clone(), heading.to_string())
            .expect("heading");
    }
    let section = |place: &str| -> Vec<Value> {
        let json = api
            .leaf_section_json(id.clone(), place.into())
            .expect("section");
        serde_json::from_str(&json).expect("json")
    };
    assert_eq!(section("dough").len(), 2);
    assert_eq!(section("Missing").len(), 0);
    let link = pinkha::leaf_link(format!("pinkha://leaf/{id}#Dough%23Rest")).expect("link");
    assert_eq!(link.leaf_id.as_deref(), Some(id.as_str()));
    assert_eq!(link.place.as_deref(), Some("Dough#Rest"));
    assert_eq!(link.heading.as_deref(), Some("Dough > Rest"));
    assert!(pinkha::leaf_link("https://pinkha.app#a".into()).is_none());
}
