//! Edits of several blocks at once through the FFI, on both libraries: what
//! an edit returns is what the leaf holds when read again, its ids stay
//! usable, and undoing it brings back the leaf exactly.

use std::sync::Arc;

use pinkha::ffi::LocalVaultFiles;
use pinkha::infrastructure::vault::store::MemoryFileSystem;
use pinkha::{
    BlockKindFfi, BlockSelectionActionFfi as Action, BlockSelectionOutcomeFfi, PinkhaApi,
    PinkhaError,
};
use serde_json::{Value, json};
use uuid::Uuid;

struct Library {
    name: &'static str,
    api: PinkhaApi,
    dir: std::path::PathBuf,
}

impl Drop for Library {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn libraries() -> Vec<Library> {
    let dir = || {
        let dir = std::env::temp_dir().join(format!("pinkha-selection-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        dir
    };
    let classic_dir = dir();
    let classic = PinkhaApi::new(classic_dir.join("pinkha.db").to_string_lossy().into_owned())
        .expect("classic");
    let vault_dir = dir();
    let vault = PinkhaApi::open_vault(
        Arc::new(LocalVaultFiles::new(MemoryFileSystem::default())),
        ":memory:".to_string(),
        vault_dir.to_string_lossy().into_owned(),
    )
    .expect("vault");
    vec![
        Library {
            name: "classic",
            api: classic,
            dir: classic_dir,
        },
        Library {
            name: "vault",
            api: vault,
            dir: vault_dir,
        },
    ]
}

fn block(content: Value, children: Vec<Value>) -> Value {
    json!({ "id": Uuid::new_v4().to_string(), "content": content, "children": children })
}

fn bullet(text: &str, children: Vec<Value>) -> Value {
    block(
        json!({ "BulletedListItem": [{ "content": text, "styles": [] }] }),
        children,
    )
}

/// `Fruit [Apple, Pear]`, `Vegetables`, a picture, a source Pinkha keeps as
/// it is, a paragraph with a bold word.
fn seed(library: &Library) -> String {
    let leaf = library.api.create_leaf("List".into()).expect("leaf");
    let blocks = [
        bullet(
            "Fruit",
            vec![bullet("Apple", vec![]), bullet("Pear", vec![])],
        ),
        bullet("Vegetables", vec![]),
        block(
            json!({ "Image": { "file": "0b1c.jpg", "caption": [], "width": "Full" } }),
            vec![],
        ),
        block(
            json!({ "Raw": { "markdown": "<div>\nkept as it is\n</div>" } }),
            vec![],
        ),
        block(
            json!({ "Text": [
                { "content": "A ", "styles": [] },
                { "content": "bold", "styles": ["Bold"] },
                { "content": " word.", "styles": [] },
            ] }),
            vec![],
        ),
    ];
    for (index, block) in blocks.iter().enumerate() {
        library
            .api
            .insert_block_tree(leaf.clone(), block.to_string(), None, index as u32)
            .expect("insert");
    }
    leaf
}

fn read(library: &Library, leaf: &str) -> Value {
    let json = library.api.get_leaf_json(leaf.to_string()).expect("leaf");
    serde_json::from_str::<Value>(&json).expect("json")["blocks"].take()
}

fn text_of(block: &Value) -> String {
    let content = &block["content"];
    if let Some(markdown) = content["Raw"]["markdown"].as_str() {
        return markdown.to_string();
    }
    if let Some(file) = content["Image"]["file"].as_str() {
        return file.to_string();
    }
    let Some(inner) = content.as_object().and_then(|o| o.values().next()) else {
        return String::new();
    };
    let spans = if inner.is_array() {
        inner
    } else {
        &inner["text"]
    };
    spans
        .as_array()
        .map(|s| s.iter().filter_map(|t| t["content"].as_str()).collect())
        .unwrap_or_default()
}

/// `Fruit[Apple Pear] Vegetables`.
fn outline(blocks: &Value) -> String {
    blocks
        .as_array()
        .expect("blocks")
        .iter()
        .map(|b| match outline(&b["children"]).as_str() {
            "" => text_of(b),
            children => format!("{}[{children}]", text_of(b)),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn all(blocks: &Value) -> Vec<(String, String)> {
    blocks
        .as_array()
        .expect("blocks")
        .iter()
        .flat_map(|b| {
            let id = b["id"].as_str().expect("id").to_string();
            std::iter::once((text_of(b), id)).chain(all(&b["children"]))
        })
        .collect()
}

fn ids(blocks: &Value, texts: &[&str]) -> Vec<String> {
    let all = all(blocks);
    texts
        .iter()
        .map(|text| {
            all.iter()
                .find(|(t, _)| t == text)
                .unwrap_or_else(|| panic!("no block {text}"))
                .1
                .clone()
        })
        .collect()
}

fn blocks_of(outcome: &BlockSelectionOutcomeFfi) -> Value {
    serde_json::from_str(&outcome.blocks_json).expect("blocks")
}

const PICTURE: &str = "0b1c.jpg";
const SOURCE: &str = "<div>\nkept as it is\n</div>";

#[test]
fn every_action_returns_the_leaf_as_saved_and_undoes_exactly() {
    let actions = [
        Action::ChangeKind {
            kind: BlockKindFfi::Numbered,
        },
        Action::ChangeKind {
            kind: BlockKindFfi::Callout,
        },
        Action::ChangeKind {
            kind: BlockKindFfi::Heading6,
        },
        Action::ChangeKind {
            kind: BlockKindFfi::Code,
        },
        Action::SetTextColor {
            color: Some("red".into()),
        },
        Action::SetBackgroundColor {
            color: Some("yellow".into()),
        },
        Action::Indent,
        Action::Outdent,
        Action::Duplicate,
        Action::Delete,
    ];
    for action in actions {
        for library in libraries() {
            let context = format!("{action:?} on {}", library.name);
            let leaf = seed(&library);
            let before = read(&library, &leaf);
            let selected = ids(&before, &["Pear", "Vegetables", PICTURE, SOURCE]);

            let edited = library
                .api
                .edit_blocks(leaf.clone(), selected, action.clone())
                .unwrap_or_else(|e| panic!("{context}: {e:?}"));
            assert!(edited.changed > 0, "{context}");
            assert_eq!(blocks_of(&edited), read(&library, &leaf), "{context}");

            let undone = library
                .api
                .restore_blocks(leaf.clone(), edited.previous_blocks_json.clone())
                .unwrap_or_else(|e| panic!("undo {context}: {e:?}"));
            assert_eq!(read(&library, &leaf), before, "undo {context}");

            library
                .api
                .restore_blocks(leaf.clone(), undone.previous_blocks_json)
                .unwrap_or_else(|e| panic!("redo {context}: {e:?}"));
            assert_eq!(
                outline(&read(&library, &leaf)),
                outline(&blocks_of(&edited)),
                "redo {context}"
            );
        }
    }
}

#[test]
fn a_change_of_type_skips_the_picture_and_the_source() {
    for library in libraries() {
        let leaf = seed(&library);
        let before = read(&library, &leaf);
        let everything: Vec<String> = all(&before).into_iter().map(|(_, id)| id).collect();

        let outcome = library
            .api
            .edit_blocks(
                leaf.clone(),
                everything,
                Action::ChangeKind {
                    kind: BlockKindFfi::Todo,
                },
            )
            .expect("change");

        assert_eq!(
            (outcome.changed, outcome.skipped),
            (5, 2),
            "{}",
            library.name
        );
        let after = read(&library, &leaf);
        assert_eq!(outline(&after), outline(&before), "{}", library.name);
        assert_eq!(after[2]["content"], before[2]["content"]);
        assert_eq!(after[3]["content"], before[3]["content"]);
        assert_eq!(
            after[4]["content"]["Todo"]["text"],
            before[4]["content"]["Text"]
        );
    }
}

/// The bug behind « drag and drop is broken, lists most »: a dragged child,
/// or the children of a dragged parent, were left where they were on disk.
#[test]
fn a_move_reaches_the_children_and_survives_a_reload() {
    for library in libraries() {
        let leaf = seed(&library);
        let before = read(&library, &leaf);
        let [pear, apple, fruit, vegetables] =
            <[String; 4]>::try_from(ids(&before, &["Pear", "Apple", "Fruit", "Vegetables"]))
                .expect("four");
        let start = |s: &str| {
            assert!(
                outline(&read(&library, &leaf)).starts_with(s),
                "{}: {}",
                library.name,
                outline(&read(&library, &leaf))
            )
        };

        let moved = library
            .api
            .move_blocks(leaf.clone(), vec![pear], Some(apple))
            .expect("move a child");
        assert_eq!(moved.changed, 1);
        start("Fruit[Pear Apple] Vegetables");

        // The ids the first move returned still name the same blocks.
        assert_eq!(ids(&blocks_of(&moved), &["Fruit"]), vec![fruit.clone()]);
        library
            .api
            .move_blocks(leaf.clone(), vec![vegetables], Some(fruit))
            .expect("move a parent");
        start("Vegetables Fruit[Pear Apple]");
    }
}

#[test]
fn copies_can_be_edited_at_once() {
    for library in libraries() {
        let leaf = seed(&library);
        let selected = ids(&read(&library, &leaf), &["Fruit", "Apple", "Pear"]);
        let copied = library
            .api
            .edit_blocks(leaf.clone(), selected, Action::Duplicate)
            .expect("duplicate");
        assert_eq!(copied.created_ids.len(), 3);
        library
            .api
            .edit_blocks(leaf.clone(), copied.created_ids, Action::Delete)
            .expect("delete the copies");
        assert!(
            outline(&read(&library, &leaf)).starts_with("Fruit[Apple Pear] Vegetables"),
            "{}",
            library.name
        );
    }
}

#[test]
fn copied_blocks_are_pasted_into_another_leaf_as_they_were() {
    for library in libraries() {
        let source = seed(&library);
        let before = read(&library, &source);
        let every_block: Vec<String> = all(&before).into_iter().map(|(_, id)| id).collect();
        let copied = library
            .api
            .copy_blocks(source.clone(), every_block)
            .expect("copy");
        assert_eq!(read(&library, &source), before, "{}", library.name);
        assert_eq!(copied.file, None);
        assert!(copied.text.contains("- Fruit"), "{}", copied.text);

        let target = library.api.create_leaf("Other".into()).expect("leaf");
        let line = library
            .api
            .add_block(target.clone(), json!({ "Text": [] }).to_string())
            .expect("line");
        let outcome = library
            .api
            .paste_copied_blocks(target.clone(), line, copied.blocks_json)
            .expect("paste");
        let pasted = read(&library, &target);
        assert_eq!(pasted, blocks_of(&outcome), "{}", library.name);
        assert_eq!(outline(&pasted), outline(&before));
        let old = all(&before);
        assert!(
            all(&pasted)
                .iter()
                .all(|(_, id)| old.iter().all(|(_, other)| other != id)),
            "{}: a pasted block has an id of its own",
            library.name
        );
        library
            .api
            .restore_blocks(target.clone(), outcome.previous_blocks_json)
            .expect("undo");
        assert_eq!(all(&read(&library, &target)).len(), 1);
    }
}

#[test]
fn bad_input_is_refused() {
    for library in libraries() {
        let leaf = seed(&library);
        let refused = |result: Result<BlockSelectionOutcomeFfi, PinkhaError>| {
            assert!(
                matches!(result, Err(PinkhaError::InvalidOperation { .. })),
                "{result:?}"
            )
        };
        let api = &library.api;
        refused(api.edit_blocks("no".into(), vec![], Action::Delete));
        refused(api.edit_blocks(leaf.clone(), vec!["no".into()], Action::Delete));
        refused(api.edit_blocks(
            leaf.clone(),
            vec![],
            Action::SetTextColor {
                color: Some("x".repeat(70_000)),
            },
        ));
        refused(api.move_blocks(leaf.clone(), vec![], Some("no".into())));
        refused(api.restore_blocks(leaf.clone(), "{}".into()));
        let unknown = api.edit_blocks(Uuid::new_v4().to_string(), vec![], Action::Delete);
        assert!(matches!(unknown, Err(PinkhaError::NotFound { .. })));
    }
}
