//! An edit of the editor after a change made elsewhere is a conflict, met
//! **before** the edit reads the leaf (PHASE-2-VAULT-APP § 4.5, deviation 6
//! of S4). Through the FFI and the foreign trait, as on the iPhone.
//!
//! Each FFI edit loads the leaf again. From a text changed elsewhere, that
//! load deals the ids of the blocks again (they derive from positions), so
//! a block edit used to miss its block — `NotFound(block)` — before the
//! save's guard could name the conflict. Swift had to read that `NotFound`
//! as a conflict, and a real `NotFound` looked the same.

mod vault_support;

use std::io;
use std::sync::{Arc, Mutex};

use pinkha::ffi::LocalVaultFiles;
use pinkha::infrastructure::vault::store::fs::TrashOutcome;
use pinkha::infrastructure::vault::store::{
    DirEntry, FileStat, Fingerprint, MemoryFileSystem, VaultFileSystem,
};
use pinkha::{BlockKindFfi, BlockSelectionActionFfi, PinkhaApi, PinkhaError};
use proptest::prelude::*;
use serde_json::Value;
use uuid::Uuid;

/// A vault in memory that can change one file right after Pinkha reads it:
/// another app writing in the instant between two reads of one edit.
#[derive(Debug, Default)]
struct Files {
    inner: MemoryFileSystem,
    after_next_read: Mutex<Option<(String, String)>>,
}

impl VaultFileSystem for Files {
    fn read_bytes(&self, path: &str) -> io::Result<Vec<u8>> {
        let bytes = self.inner.read_bytes(path)?;
        let mut armed = self
            .after_next_read
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if armed.as_ref().is_some_and(|(p, _)| p == path)
            && let Some((path, text)) = armed.take()
        {
            self.inner.write_externally(&path, &text)?;
        }
        Ok(bytes)
    }
    fn write_atomic_if(
        &self,
        path: &str,
        contents: &[u8],
        expected: Option<&Fingerprint>,
    ) -> io::Result<()> {
        self.inner.write_atomic_if(path, contents, expected)
    }
    fn create_dir_all(&self, path: &str) -> io::Result<()> {
        self.inner.create_dir_all(path)
    }
    fn list(&self, dir: &str) -> io::Result<Vec<DirEntry>> {
        self.inner.list(dir)
    }
    fn stat(&self, path: &str) -> io::Result<Option<FileStat>> {
        self.inner.stat(path)
    }
    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        self.inner.rename(from, to)
    }
    fn move_to_trash(&self, path: &str) -> io::Result<TrashOutcome> {
        self.inner.move_to_trash(path)
    }
    fn remove_empty_dir(&self, path: &str) -> io::Result<()> {
        self.inner.remove_empty_dir(path)
    }
}

struct Vault {
    api: PinkhaApi,
    host: Arc<LocalVaultFiles<Files>>,
    cache: std::path::PathBuf,
}

impl Vault {
    fn open() -> Self {
        let host = Arc::new(LocalVaultFiles::new(Files::default()));
        let cache = std::env::temp_dir().join(format!("pinkha-edit-guard-{}", Uuid::new_v4()));
        let api = PinkhaApi::open_vault(
            host.clone(),
            ":memory:".to_string(),
            cache.to_string_lossy().into_owned(),
        )
        .expect("open_vault");
        Self { api, host, cache }
    }

    fn files(&self) -> &MemoryFileSystem {
        &self.host.inner().inner
    }

    fn path_of(&self, title: &str) -> String {
        self.files()
            .files()
            .into_keys()
            .find(|p| p.ends_with(&format!("{title}.md")))
            .unwrap_or_else(|| panic!("no file for {title}"))
    }

    /// Another app puts a paragraph first in the leaf's body: every block
    /// moves one place down, and so do the ids derived from positions.
    fn prepend_elsewhere(&self, title: &str, paragraph: &str) {
        let path = self.path_of(title);
        let text = self.files().read(&path).expect("text");
        self.files()
            .write_externally(&path, &with_first_paragraph(&text, paragraph))
            .expect("edit elsewhere");
    }

    fn append_elsewhere(&self, title: &str, paragraph: &str) {
        let path = self.path_of(title);
        let text = self.files().read(&path).expect("text");
        self.files()
            .write_externally(&path, &format!("{text}\n{paragraph}\n"))
            .expect("edit elsewhere");
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.cache);
    }
}

fn with_first_paragraph(text: &str, paragraph: &str) -> String {
    let body = text
        .strip_prefix("---\n")
        .and_then(|rest| rest.find("\n---\n").map(|end| 4 + end + 5))
        .unwrap_or(0);
    format!("{}{paragraph}\n\n{}", &text[..body], &text[body..])
}

fn text_block(text: &str) -> String {
    format!(r#"{{"Text":[{{"content":"{text}","styles":[]}}]}}"#)
}

/// The leaf the editor holds: `Farine.` (with the child `Bio.`), `Eau.`,
/// `Sel.` — and the ids it was served, as Swift decodes them.
struct Served {
    leaf: String,
    json: String,
    farine: String,
    bio: String,
    eau: String,
    sel: String,
}

fn serve(api: &PinkhaApi, leaf: &str) -> (String, Vec<(String, Vec<String>)>) {
    let json = api.get_leaf_json(leaf.to_string()).expect("serve");
    let value: Value = serde_json::from_str(&json).expect("json");
    let blocks = value["blocks"]
        .as_array()
        .expect("blocks")
        .iter()
        .map(|b| {
            let children = b["children"]
                .as_array()
                .map(|c| {
                    c.iter()
                        .map(|c| c["id"].as_str().expect("id").to_string())
                        .collect()
                })
                .unwrap_or_default();
            (b["id"].as_str().expect("id").to_string(), children)
        })
        .collect();
    (json, blocks)
}

fn pain(vault: &Vault) -> Served {
    let api = &vault.api;
    let leaf = api.create_leaf("Pain".into()).expect("leaf");
    let farine = api
        .add_block(leaf.clone(), text_block("Farine."))
        .expect("block");
    api.add_child_block(leaf.clone(), farine, text_block("Bio."))
        .expect("child");
    api.add_block(leaf.clone(), text_block("Eau."))
        .expect("block");
    api.add_block(leaf.clone(), text_block("Sel."))
        .expect("block");
    let (json, blocks) = serve(api, &leaf);
    let [(farine, bio), (eau, _), (sel, _)] = <[_; 3]>::try_from(blocks).expect("three blocks");
    Served {
        leaf,
        json,
        farine,
        bio: bio.first().expect("child").clone(),
        eau,
        sel,
    }
}

type Edit = fn(&PinkhaApi, &Served, &str) -> Result<(), PinkhaError>;

/// Every FFI entry point that loads a leaf, changes it and saves it back.
/// (Pin, manual order, move to a shelf and compost are the Library's own
/// rewrites: they start from the file as it is and are not in conflict.)
const EDITS: &[(&str, Edit)] = &[
    ("update_leaf_title", |api, s, _| {
        api.update_leaf_title(s.leaf.clone(), "Pain de campagne".into())
    }),
    ("update_leaf_cover", |api, s, _| {
        api.update_leaf_cover(s.leaf.clone(), Some("cover.jpg".into()))
    }),
    ("update_leaf_icon", |api, s, _| {
        api.update_leaf_icon(s.leaf.clone(), Some("🍞".into()))
    }),
    ("update_leaf_accent_color", |api, s, _| {
        api.update_leaf_accent_color(s.leaf.clone(), Some("red".into()))
    }),
    ("update_leaf_locked", |api, s, _| {
        api.update_leaf_locked(s.leaf.clone(), true)
    }),
    ("update_leaf_published_at", |api, s, _| {
        api.update_leaf_published_at(s.leaf.clone(), "2026-12-16T10:00:00Z".into())
    }),
    ("update_leaf_text_direction", |api, s, _| {
        api.update_leaf_text_direction(s.leaf.clone(), Some("rtl".into()))
    }),
    ("update_leaf_theme", |api, s, _| {
        api.update_leaf_theme(s.leaf.clone(), Some("calm".into()))
    }),
    ("update_leaf_reader_settings", |api, s, _| {
        api.update_leaf_reader_settings(s.leaf.clone(), None)
    }),
    ("update_leaf_parent", |api, s, other| {
        api.update_leaf_parent(s.leaf.clone(), Some(other.to_string()))
    }),
    ("insert_block_tree", |api, s, _| {
        let mut block: Value = serde_json::from_str(&s.json).expect("json");
        let mut block = block["blocks"][1].take();
        block["id"] = Value::String(Uuid::new_v4().to_string());
        api.insert_block_tree(s.leaf.clone(), block.to_string(), None, 0)
    }),
    ("add_block", |api, s, _| {
        api.add_block(s.leaf.clone(), text_block("Levain."))
            .map(|_| ())
    }),
    ("add_child_block", |api, s, _| {
        api.add_child_block(s.leaf.clone(), s.eau.clone(), text_block("Filtrée."))
            .map(|_| ())
    }),
    ("update_block", |api, s, _| {
        api.update_block(s.leaf.clone(), s.eau.clone(), text_block("Eau tiède."))
    }),
    ("set_block_color", |api, s, _| {
        api.set_block_color(s.leaf.clone(), s.eau.clone(), Some("blue".into()))
    }),
    ("set_block_background_color", |api, s, _| {
        api.set_block_background_color(s.leaf.clone(), s.eau.clone(), Some("yellow".into()))
    }),
    ("set_block_text_direction", |api, s, _| {
        api.set_block_text_direction(s.leaf.clone(), s.eau.clone(), Some("rtl".into()))
    }),
    ("delete_block", |api, s, _| {
        api.delete_block(s.leaf.clone(), s.eau.clone())
    }),
    ("duplicate_block", |api, s, _| {
        api.duplicate_block(s.leaf.clone(), s.eau.clone())
            .map(|_| ())
    }),
    ("reorder_blocks", |api, s, _| {
        api.reorder_blocks(
            s.leaf.clone(),
            vec![s.sel.clone(), s.eau.clone(), s.farine.clone()],
        )
    }),
    ("reorder_child_blocks", |api, s, _| {
        api.reorder_child_blocks(s.leaf.clone(), s.farine.clone(), vec![s.bio.clone()])
    }),
    ("move_block", |api, s, _| {
        api.move_block(s.leaf.clone(), s.sel.clone(), Some(s.farine.clone()))
    }),
    ("indent_block", |api, s, _| {
        api.indent_block(s.leaf.clone(), s.eau.clone())
    }),
    ("outdent_block", |api, s, _| {
        api.outdent_block(s.leaf.clone(), s.bio.clone())
    }),
    ("edit_blocks", |api, s, _| {
        api.edit_blocks(
            s.leaf.clone(),
            vec![s.eau.clone(), s.sel.clone()],
            BlockSelectionActionFfi::ChangeKind {
                kind: BlockKindFfi::Todo,
            },
        )
        .map(|_| ())
    }),
    ("move_blocks", |api, s, _| {
        api.move_blocks(s.leaf.clone(), vec![s.sel.clone()], Some(s.farine.clone()))
            .map(|_| ())
    }),
    ("restore_blocks", |api, s, _| {
        let mut leaf: Value = serde_json::from_str(&s.json).expect("json");
        leaf["blocks"][0]["color"] = Value::String("red".into());
        api.restore_blocks(s.leaf.clone(), leaf["blocks"].to_string())
            .map(|_| ())
    }),
];

#[test]
fn every_edit_after_a_change_made_elsewhere_is_a_conflict_and_writes_nothing() {
    for (name, edit) in EDITS {
        let vault = Vault::open();
        let other = vault.api.create_leaf("Levain".into()).expect("leaf");
        let served = pain(&vault);
        // Untouched, the same edit goes through: the conflict below is the
        // change elsewhere, nothing else.
        let control = Vault::open();
        let control_other = control.api.create_leaf("Levain".into()).expect("leaf");
        let control_served = pain(&control);
        edit(&control.api, &control_served, &control_other)
            .unwrap_or_else(|e| panic!("{name} on an unchanged file: {e:?}"));

        vault.prepend_elsewhere("Pain", "Ajouté sur le Mac.");
        let before = vault.files().files();
        vault.files().clear_writes();

        let refused = edit(&vault.api, &served, &other).expect_err(name);
        assert!(
            matches!(&refused, PinkhaError::Conflict { id } if *id == served.leaf),
            "{name}: {refused:?}"
        );
        assert_eq!(vault.files().files(), before, "{name}: not one byte");
        assert!(
            vault.files().writes().is_empty(),
            "{name}: {:?}",
            vault.files().writes()
        );
    }
}

#[test]
fn the_same_edits_go_through_once_the_editor_has_the_new_text() {
    for (name, edit) in EDITS {
        let vault = Vault::open();
        let other = vault.api.create_leaf("Levain".into()).expect("leaf");
        pain(&vault);
        vault.append_elsewhere("Pain", "Ajouté sur le Mac.");
        // The editor reloads: its ids are those of the new text.
        let served = {
            let leaf = vault.api.list_leaves().expect("list");
            let leaf = leaf
                .iter()
                .find(|m| m.title_plain == "Pain")
                .expect("Pain")
                .id
                .clone();
            let (json, blocks) = serve(&vault.api, &leaf);
            Served {
                farine: blocks[0].0.clone(),
                bio: blocks[0].1[0].clone(),
                eau: blocks[1].0.clone(),
                sel: blocks[2].0.clone(),
                leaf,
                json,
            }
        };
        edit(&vault.api, &served, &other).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let after = vault.api.get_leaf_json(served.leaf.clone()).expect("leaf");
        assert!(
            after.contains("Ajouté sur le Mac."),
            "{name}: the other version is kept\n{after}"
        );
    }
}

#[test]
fn a_change_between_the_check_and_the_edits_own_read_is_still_a_conflict() {
    let vault = Vault::open();
    let served = pain(&vault);
    let path = vault.path_of("Pain");
    let text = vault.files().read(&path).expect("text");
    // The check reads the file as served; the change lands right after, so
    // the edit's own load reads the new text and misses its block.
    *vault
        .host
        .inner()
        .after_next_read
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some((
        path.clone(),
        with_first_paragraph(&text, "Ajouté au même moment."),
    ));
    let refused = vault
        .api
        .update_block(
            served.leaf.clone(),
            served.eau.clone(),
            text_block("Tiède."),
        )
        .unwrap_err();
    assert!(
        matches!(&refused, PinkhaError::Conflict { id } if *id == served.leaf),
        "{refused:?}"
    );
    assert!(
        vault
            .files()
            .read(&path)
            .expect("text")
            .contains("Ajouté au même moment."),
        "the other write survived"
    );
}

#[test]
fn a_real_not_found_is_still_not_found() {
    let vault = Vault::open();
    let served = pain(&vault);
    let missing = Uuid::new_v4().to_string();
    let refused = vault
        .api
        .update_block(served.leaf.clone(), missing.clone(), text_block("x"))
        .unwrap_err();
    assert!(
        matches!(&refused, PinkhaError::NotFound { id } if *id == missing),
        "{refused:?}"
    );
    let gone = Uuid::new_v4().to_string();
    let refused = vault
        .api
        .update_leaf_title(gone.clone(), "x".into())
        .unwrap_err();
    assert!(
        matches!(&refused, PinkhaError::NotFound { id } if *id == gone),
        "{refused:?}"
    );
}

#[test]
fn block_ids_stay_put_across_the_reload_of_each_edit_while_the_file_is_unchanged() {
    let vault = Vault::open();
    let api = &vault.api;
    let s = pain(&vault);
    // The editor keeps the ids it was served, and never reloads: each call
    // below loads the leaf again in Rust, after the previous one moved the
    // blocks around.
    api.update_block(s.leaf.clone(), s.eau.clone(), text_block("Eau tiède."))
        .expect("update");
    api.move_block(s.leaf.clone(), s.sel.clone(), Some(s.farine.clone()))
        .expect("move under Farine");
    api.reorder_blocks(s.leaf.clone(), vec![s.eau.clone(), s.farine.clone()])
        .expect("reorder");
    api.outdent_block(s.leaf.clone(), s.sel.clone())
        .expect("outdent");
    api.delete_block(s.leaf.clone(), s.eau.clone())
        .expect("delete the first");
    api.set_block_color(s.leaf.clone(), s.bio.clone(), Some("green".into()))
        .expect("child");
    api.update_block(s.leaf.clone(), s.sel.clone(), text_block("Sel fin."))
        .expect("update after all the moves");

    let (json, blocks) = serve(api, &s.leaf);
    assert_eq!(
        blocks,
        vec![
            (s.farine.clone(), vec![s.bio.clone()]),
            (s.sel.clone(), vec![]),
        ],
        "{json}"
    );
    assert!(json.contains("Sel fin.") && !json.contains("Eau tiède."));
}

// ---------------------------------------------------------------------------
// The property: whatever the editor does, and whatever happens elsewhere,
// an edit either goes through or is a conflict that writes nothing — never
// a `NotFound` for a block the editor holds.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Step {
    Update(usize, String),
    Color(usize),
    Add(String),
    Delete(usize),
    PrependElsewhere(String),
    AppendElsewhere(String),
    Reopen,
}

fn step() -> impl Strategy<Value = Step> {
    let word = "[a-z]{1,8}";
    prop_oneof![
        3 => (0usize..8, word).prop_map(|(i, w)| Step::Update(i, w)),
        1 => (0usize..8).prop_map(Step::Color),
        2 => word.prop_map(Step::Add),
        1 => (0usize..8).prop_map(Step::Delete),
        1 => word.prop_map(Step::PrependElsewhere),
        1 => word.prop_map(Step::AppendElsewhere),
        1 => Just(Step::Reopen),
    ]
}

/// What a successful edit changes in the ids the editor holds.
enum Held {
    Same,
    With(String),
    Without(String),
}

fn top_ids(api: &PinkhaApi, leaf: &str) -> Vec<String> {
    serve(api, leaf).1.into_iter().map(|(id, _)| id).collect()
}

proptest! {
    #![proptest_config(vault_support::proptest_ci::config(64))]

    #[test]
    fn an_edit_goes_through_or_is_a_conflict_never_a_lost_block(
        steps in proptest::collection::vec(step(), 1..16),
    ) {
        let vault = Vault::open();
        let api = &vault.api;
        let leaf = api.create_leaf("Pain".into()).expect("leaf");
        api.add_block(leaf.clone(), text_block("Farine.")).expect("block");
        // The editor's model: the ids it holds, and whether the file
        // changed since it was served.
        let mut held = top_ids(api, &leaf);
        let mut stale = false;
        for step in &steps {
            let pick = |i: usize| held[i % held.len()].clone();
            let before = vault.files().files();
            let outcome = match step {
                Step::PrependElsewhere(w) => {
                    vault.prepend_elsewhere("Pain", w);
                    stale = true;
                    continue;
                }
                Step::AppendElsewhere(w) => {
                    vault.append_elsewhere("Pain", w);
                    stale = true;
                    continue;
                }
                Step::Reopen => {
                    held = top_ids(api, &leaf);
                    stale = false;
                    continue;
                }
                Step::Update(i, w) => api
                    .update_block(leaf.clone(), pick(*i), text_block(w))
                    .map(|_| Held::Same),
                Step::Color(i) => api
                    .set_block_color(leaf.clone(), pick(*i), Some("red".into()))
                    .map(|_| Held::Same),
                Step::Delete(i) if held.len() > 1 => {
                    let block = pick(*i);
                    api.delete_block(leaf.clone(), block.clone())
                        .map(|_| Held::Without(block))
                }
                Step::Delete(_) => continue,
                Step::Add(w) => api.add_block(leaf.clone(), text_block(w)).map(Held::With),
            };
            match outcome {
                Ok(change) => {
                    prop_assert!(!stale, "{:?} went through over a change made elsewhere", step);
                    match change {
                        Held::Same => {}
                        Held::With(added) => held.push(added),
                        Held::Without(deleted) => held.retain(|id| *id != deleted),
                    }
                }
                Err(PinkhaError::Conflict { id }) => {
                    prop_assert!(stale, "{:?}: a conflict on an unchanged file", step);
                    prop_assert_eq!(&id, &leaf);
                    prop_assert!(vault.files().files() == before, "{:?} wrote over the other version", step);
                }
                Err(other) => prop_assert!(false, "{:?}: {:?}", step, other),
            }
        }
    }
}
