//! The rules only a vault has (VAULT-FORMAT §§ 1.3, 2, 3, 5, 9.7, 17). The
//! port contract itself is `tests/contract_repositories.rs`.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::FixedOffset;

use super::*;
use crate::application::book_repository::BookRepository;
use crate::application::repository::LeafRepository;
use crate::application::shelf_repository::ShelfRepository;
use crate::domain::book::{Book, Entry, Property, PropertyType, PropertyValue};
use crate::domain::leaf::Leaf;

fn runs(text: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: text.into(),
        styles: vec![],
    }]
}

fn link(text: &str, to: Uuid) -> Vec<InlineText> {
    vec![InlineText {
        content: text.into(),
        styles: vec![InlineStyle::Link(format!("pinkha://leaf/{to}"))],
    }]
}

fn open(fs: &Arc<MemoryFileSystem>) -> MarkdownVaultStore {
    MarkdownVaultStore::open(
        fs.clone(),
        ":memory:",
        Box::new(FixedOffset::east_opt(3600).expect("offset")),
    )
    .expect("open")
}

fn vault_with(files: &[(&str, &str)]) -> (MarkdownVaultStore, Arc<MemoryFileSystem>) {
    let fs = Arc::new(MemoryFileSystem::new());
    for (path, text) in files {
        fs.write_atomic(path, text).expect("seed");
    }
    fs.clear_writes();
    (open(&fs), fs)
}

fn read(fs: &MemoryFileSystem, path: &str) -> String {
    fs.read(path)
        .unwrap_or_else(|_| panic!("{path} should exist"))
}

const OBSIDIAN_NOTE: &str =
    include_str!("../../../../utilities/docs/vault-samples/Note écrite par Obsidian.md");

/// Loads the sample vault (`utilities/docs/vault-samples/`) into memory.
fn sample_vault() -> Arc<MemoryFileSystem> {
    fn walk(dir: &std::path::Path, root: &std::path::Path, fs: &MemoryFileSystem) {
        for entry in std::fs::read_dir(dir).expect("samples").flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, fs);
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                let relative = path.strip_prefix(root).expect("inside").to_string_lossy();
                fs.write_atomic(&relative, &text).expect("seed");
            }
        }
    }
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("utilities/docs/vault-samples");
    let fs = Arc::new(MemoryFileSystem::new());
    walk(&root, &root, &fs);
    fs.clear_writes();
    fs
}

// ------------------------------------------------------------ § 1.3, § 2.7

#[test]
fn opening_and_reading_the_sample_vault_writes_nothing() {
    let fs = sample_vault();
    let store = open(&fs);
    let leaves = LeafRepository::list(&store).expect("leaves");
    assert!(leaves.len() > 20, "{} leaves", leaves.len());
    for meta in &leaves {
        LeafRepository::load(&store, meta.id).expect("every leaf loads");
    }
    let books = BookRepository::list_meta(&store).expect("books");
    let names: Vec<String> = books.iter().map(|b| plain(&b.title)).collect();
    assert!(names.contains(&"Lectures".to_string()) && names.contains(&"Auteurs".to_string()));
    for book in &books {
        BookRepository::load(&store, book.id).expect("every book loads");
    }
    let shelves = ShelfRepository::list(&store).expect("shelves");
    assert_eq!(
        shelves.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
        vec!["Recettes"]
    );
    let deleted = LeafRepository::list_deleted(&store).expect("compost");
    assert_eq!(deleted.len(), 1, "Ancienne recette");
    store.rebuild_index().expect("rebuild");
    assert!(fs.writes().is_empty(), "reading wrote {:?}", fs.writes());
}

#[test]
fn the_sample_book_reads_with_its_rows_and_subpages() {
    let fs = sample_vault();
    let store = open(&fs);
    let lectures = BookRepository::list_meta(&store)
        .expect("books")
        .into_iter()
        .find(|b| plain(&b.title) == "Lectures")
        .expect("Lectures");
    let book = BookRepository::load(&store, lectures.id).expect("load");
    // Three rows; `Dune/Notes de lecture.md` is a sub-page, not a row (§ 9.1).
    assert_eq!(book.entries.len(), 3);
    let pain = LeafRepository::list(&store)
        .expect("leaves")
        .into_iter()
        .find(|m| plain(&m.title) == "Levain")
        .expect("Levain");
    let parent =
        LeafRepository::load(&store, pain.parent_leaf_id.expect("a sub-page")).expect("Pain");
    assert_eq!(plain(&parent.title), "Pain");
}

#[test]
fn hidden_folders_are_never_read_nor_written() {
    let (store, fs) = vault_with(&[
        (".obsidian/app.json", "{}"),
        (
            ".obsidian/Note.md",
            "---\nid: 6f1c9a5e-2b7d-4c3e-8a41-5d0e7b92c3f8\n---\n",
        ),
        (".trash/Jetée.md", "texte"),
        (".pinkha/Cache.md", "texte"),
        ("_assets/Image.md", "pas une feuille"),
        ("Vraie.md", "Bonjour"),
    ]);
    let leaves = LeafRepository::list(&store).expect("list");
    assert_eq!(leaves.len(), 1);
    // `.trash/` is the Compost: read, but never live, never searched.
    let composted = LeafRepository::list_deleted(&store).expect("compost");
    assert_eq!(composted.len(), 1);
    assert_eq!(plain(&composted[0].title), "Jetée");
    assert!(store.search_leaves("texte").expect("search").is_empty());
    let mut leaf = LeafRepository::load(&store, leaves[0].id).expect("load");
    leaf.title = runs("Renommée");
    LeafRepository::save(&store, &leaf).expect("save");
    LeafRepository::delete(&store, leaf.id).expect("delete");
    assert!(fs.writes().iter().all(|p| !p.starts_with(".obsidian")));
    assert_eq!(read(&fs, ".obsidian/app.json"), "{}");
}

/// Obsidian's « Move to Obsidian trash » puts files in `.trash/`, flat as
/// far as we know (unverified): Pinkha reads them whatever the layout, and
/// a file with no known origin comes back to the root (§ 20).
#[test]
fn files_obsidian_trashed_are_in_the_compost_and_come_back_to_the_root() {
    let (store, fs) = vault_with(&[
        (".trash/Flat note.md", "Jetée par Obsidian.\n"),
        (".trash/A folder/Inside.md", "Dans un dossier jeté.\n"),
    ]);
    let composted = LeafRepository::list_deleted(&store).expect("compost");
    assert_eq!(composted.len(), 2);
    let flat = composted
        .iter()
        .find(|m| plain(&m.title) == "Flat note")
        .expect("flat")
        .id;
    LeafRepository::restore(&store, flat).expect("restore");
    assert!(fs.files().contains_key("Flat note.md"), "{:?}", fs.files());
    assert!(LeafRepository::load(&store, flat).is_ok());
}

/// A live leaf Obsidian moves to `.trash/` flat comes back to its own
/// folder: the index remembered where it lived.
#[test]
fn a_leaf_obsidian_trashed_returns_to_the_folder_the_index_remembers() {
    let (store, fs) = vault_with(&[]);
    let shelf = ShelfRepository::create(&store, "Rayon", None).expect("shelf");
    let mut doc = Leaf::new(runs("Rangée"));
    doc.shelf_id = Some(shelf.id);
    LeafRepository::save(&store, &doc).expect("save");
    fs.rename("Rayon/Rangée.md", ".trash/Rangée.md")
        .expect("Obsidian trashes it");
    store.rebuild_index().expect("reindex");
    assert_eq!(
        LeafRepository::list_deleted(&store).expect("compost")[0].id,
        doc.id
    );
    LeafRepository::restore(&store, doc.id).expect("restore");
    assert_eq!(
        store.leaf_path(doc.id).expect("path").as_deref(),
        Some("Rayon/Rangée.md")
    );
    assert_eq!(
        LeafRepository::load(&store, doc.id).expect("load").shelf_id,
        Some(shelf.id)
    );
}

// ------------------------------------------------------------ § 5.2, § 1.2

#[test]
fn a_note_without_id_gets_one_only_at_pinkhas_first_write() {
    let (store, fs) = vault_with(&[("Note.md", OBSIDIAN_NOTE)]);
    let id = LeafRepository::list(&store).expect("list")[0].id;
    store.rebuild_index().expect("rebuild");
    assert_eq!(
        LeafRepository::list(&store).expect("list")[0].id,
        id,
        "provisional ids are stable"
    );
    let leaf = LeafRepository::load(&store, id).expect("load");
    assert!(fs.writes().is_empty());

    // An unchanged save is still Pinkha's first write: the id goes in, and
    // nothing else moves.
    LeafRepository::save(&store, &leaf).expect("save");
    let text = read(&fs, "Note.md");
    assert!(text.starts_with(&format!("---\nid: {id}\n")), "{text}");
    let body = |t: &str| t.split_once("\n---\n").map(|(_, b)| b.to_string());
    assert_eq!(body(&text), body(OBSIDIAN_NOTE), "the body is untouched");
    assert!(text.contains("tags:\n  - exemple"));
    // Now the id is the file's: a rename outside the app keeps it (§ 5.1).
    fs.rename("Note.md", "Ailleurs.md").expect("rename outside");
    assert_eq!(
        plain(&LeafRepository::load(&store, id).expect("found by id").title),
        "Ailleurs"
    );
}

#[test]
fn editing_one_block_rewrites_only_that_block() {
    let (store, fs) = vault_with(&[("Note.md", OBSIDIAN_NOTE)]);
    let id = LeafRepository::list(&store).expect("list")[0].id;
    let mut leaf = LeafRepository::load(&store, id).expect("load");
    LeafRepository::save(&store, &leaf).expect("claim the id");
    let before = read(&fs, "Note.md");
    leaf = LeafRepository::load(&store, id).expect("load");
    leaf.blocks[0].content = BlockContent::Text(runs("Un paragraphe réécrit."));
    LeafRepository::save(&store, &leaf).expect("save");
    let after = read(&fs, "Note.md");
    let changed: Vec<(&str, &str)> = before
        .lines()
        .zip(after.lines())
        .filter(|(a, b)| a != b)
        .collect();
    assert_eq!(changed.len(), 1, "{changed:?}");
    assert_eq!(after.lines().count(), before.lines().count());
    assert!(after.contains("| Colonne | Valeur |") && after.contains("- [/] une case"));
}

#[test]
fn two_files_with_one_id_keep_the_older_one() {
    let older = "---\nid: 6f1c9a5e-2b7d-4c3e-8a41-5d0e7b92c3f8\ncreated: 2026-01-01T09:00\npinkha_created: 2026-01-01T09:00:00+01:00\n---\n\nUn\n";
    let copy = older.replace("2026-01-01", "2026-06-01");
    let (store, fs) = vault_with(&[("A.md", older), ("B copie.md", &copy)]);
    let id = Uuid::parse_str("6f1c9a5e-2b7d-4c3e-8a41-5d0e7b92c3f8").expect("uuid");
    assert_eq!(store.leaf_path(id).expect("path").as_deref(), Some("A.md"));
    let copy_id = LeafRepository::list(&store)
        .expect("list")
        .into_iter()
        .find(|m| m.id != id)
        .expect("the copy")
        .id;
    let leaf = LeafRepository::load(&store, copy_id).expect("load");
    LeafRepository::save(&store, &leaf).expect("its first write gives it its own id");
    assert!(read(&fs, "B copie.md").contains(&format!("id: {copy_id}")));
}

// ------------------------------------------------------------ § 2.5, O13

#[test]
fn discarding_moves_to_the_compost_and_restoring_moves_back() {
    let (store, fs) = vault_with(&[]);
    let shelf = ShelfRepository::create(&store, "Recettes", None).expect("shelf");
    let mut pain = Leaf::new(runs("Pain"));
    pain.shelf_id = Some(shelf.id);
    LeafRepository::save(&store, &pain).expect("save");
    let mut levain = Leaf::new(runs("Levain"));
    levain.parent_leaf_id = Some(pain.id);
    LeafRepository::save(&store, &levain).expect("save");
    assert!(fs.files().contains_key("Recettes/Pain/Levain.md"));

    LeafRepository::delete(&store, pain.id).expect("discard");
    let text = read(&fs, ".trash/Recettes/Pain.md");
    assert!(text.contains("pinkha_deleted: "));
    assert!(
        fs.files().contains_key(".trash/Recettes/Pain/Levain.md"),
        "sub-pages follow"
    );
    assert!(LeafRepository::load(&store, levain.id).is_err());

    LeafRepository::restore(&store, pain.id).expect("restore");
    assert!(!read(&fs, "Recettes/Pain.md").contains("pinkha_deleted"));
    assert_eq!(
        LeafRepository::load(&store, levain.id)
            .expect("back")
            .parent_leaf_id,
        Some(pain.id)
    );

    // O13: the shelf goes whole, with a `deleted` date in its file.
    ShelfRepository::delete(&store, shelf.id).expect("discard shelf");
    assert!(read(&fs, ".trash/Recettes/.pinkha.yaml").contains("deleted: "));
    assert!(fs.files().contains_key(".trash/Recettes/Pain.md"));
    assert!(fs.files().keys().all(|p| p.starts_with(".trash/")));
    ShelfRepository::restore(&store, shelf.id).expect("restore shelf");
    assert!(!read(&fs, "Recettes/.pinkha.yaml").contains("deleted"));
    assert_eq!(
        LeafRepository::load(&store, pain.id)
            .expect("pain")
            .shelf_id,
        Some(shelf.id)
    );
}

/// Every text the vault ever held is still somewhere: in the vault, or in
/// the system trash. A purge moves, it never deletes (decision of
/// 2026-12-16).
#[test]
fn a_purge_hands_files_to_the_system_trash_and_deletes_nothing() {
    use crate::infrastructure::no_op_unit_of_work::NoOpUnitOfWork;
    let (store, fs) = vault_with(&[
        ("Garder.md", "Un texte écrit ailleurs.\n"),
        (".trash/Obsidian.md", "Jetée par Obsidian.\n"),
    ]);
    let kept = LeafRepository::list(&store).expect("list")[0].id;
    let shelf = ShelfRepository::create(&store, "Rayon", None).expect("shelf");
    let doc = Leaf::new(runs("Éphémère"));
    LeafRepository::save(&store, &doc).expect("save");
    let mut sub = Leaf::new(runs("Sous-page"));
    sub.parent_leaf_id = Some(doc.id);
    LeafRepository::save(&store, &sub).expect("save");
    LeafRepository::move_to_shelf(&store, kept, Some(shelf.id)).expect("file");
    ShelfRepository::rename(&store, shelf.id, "Rayon renommé").expect("rename");
    ShelfRepository::delete(&store, shelf.id).expect("discard");
    ShelfRepository::restore(&store, shelf.id).expect("restore");
    LeafRepository::delete(&store, doc.id).expect("discard leaf");
    let (book, _) = sample_book();
    BookRepository::save(&store, &book).expect("book");
    BookRepository::delete(&store, book.id).expect("discard book");

    let uow = NoOpUnitOfWork::new(&store, &store, &store);
    let emptied = crate::application::use_cases::empty_trash(&uow).expect("empty the compost");
    assert_eq!(
        emptied, 3,
        "Éphémère, the book, and the note Obsidian trashed"
    );
    assert!(
        LeafRepository::list_deleted(&store)
            .expect("compost")
            .is_empty()
    );
    assert!(
        fs.files().keys().all(|p| !p.starts_with(".trash/")),
        "{:?}",
        fs.files().keys()
    );

    let trashed: Vec<String> = fs
        .trash()
        .into_iter()
        .flat_map(|(_, files)| files.into_values())
        .collect();
    let everywhere: Vec<String> = fs.files().into_values().chain(trashed.clone()).collect();
    for needle in [
        "Un texte écrit ailleurs.",
        "Jetée par Obsidian.",
        &doc.id.to_string(),
        &sub.id.to_string(),
        &book.id.to_string(),
        &book.entries[0].id.to_string(),
    ] {
        assert!(
            everywhere.iter().any(|t| t.contains(needle)),
            "{needle} lost"
        );
    }
    for needle in [doc.id, sub.id, book.id] {
        assert!(trashed.iter().any(|t| t.contains(&needle.to_string())));
    }
}

/// When the trash cannot take an item, the item stays in the compost,
/// untouched, and the purge says why. Never a fallback to deleting.
#[test]
fn a_purge_the_trash_refuses_leaves_the_item_in_the_compost() {
    let (store, fs) = vault_with(&[]);
    let doc = Leaf::new(runs("Tenace"));
    LeafRepository::save(&store, &doc).expect("save");
    LeafRepository::delete(&store, doc.id).expect("discard");
    let shelf = ShelfRepository::create(&store, "Rayon", None).expect("shelf");
    ShelfRepository::delete(&store, shelf.id).expect("discard");
    let before = fs.files();
    fs.set_trash_available(false);
    for result in [
        LeafRepository::purge(&store, doc.id),
        ShelfRepository::purge(&store, shelf.id),
    ] {
        assert!(
            matches!(result, Err(PinkhaError::TrashUnavailable { .. })),
            "{result:?}"
        );
    }
    assert_eq!(fs.files(), before, "nothing moved, nothing deleted");
    assert!(fs.trash().is_empty());
    assert_eq!(
        LeafRepository::list_deleted(&store).expect("compost").len(),
        1
    );
    assert_eq!(
        ShelfRepository::list_deleted(&store)
            .expect("compost")
            .len(),
        1
    );
    fs.set_trash_available(true);
    LeafRepository::purge(&store, doc.id).expect("purge once the trash is back");
    assert_eq!(fs.trash().len(), 1);
}

/// No code path of the vault can delete a file. Only the filesystem port
/// touches the disk, and the only removals it makes are of an **empty**
/// folder (`remove_dir`, which refuses anything else) and of its own
/// temporary file after a failed atomic write.
#[test]
fn no_code_path_in_the_vault_can_delete_a_file() {
    fn sources(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).expect("sources").flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).expect("source");
                out.push((path.to_string_lossy().into_owned(), text));
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/infrastructure/vault");
    let mut files = Vec::new();
    sources(&root, &mut files);
    // The FFI side of the vault: the adapter to the host's files, and the
    // safety net (its rotation of snapshot files lives in `library.rs`,
    // outside the vault).
    for ffi in [
        "src/ffi/vault_files.rs",
        "src/ffi/vault.rs",
        "src/ffi/vault_backup.rs",
    ] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(ffi);
        let text = std::fs::read_to_string(&path).expect("source");
        files.push((path.to_string_lossy().into_owned(), text));
    }
    assert!(files.len() > 20, "the vault sources were found");
    let deleting = [
        ["remove", "_file("].concat(),
        ["remove", "_dir_all("].concat(),
        ["remove", "_permanently"].concat(),
        ["fs::remove", "_dir("].concat(),
    ];
    for (path, text) in &files {
        // Only the code, not this test's own words.
        let code = text.split("#[cfg(test)]").next().unwrap_or(text);
        let allowed: &[(&str, usize)] = if path.ends_with("store/fs.rs") {
            // The temp file of a failed atomic write, and `remove_empty_dir`.
            &[
                ("remove_file(&temp)", 1),
                ("std::fs::remove_dir(self.resolve(path)?)", 1),
            ]
        } else {
            &[]
        };
        let mut rest = code.to_string();
        for (call, count) in allowed {
            assert_eq!(rest.matches(call).count(), *count, "{path}: {call}");
            rest = rest.replace(call, "");
        }
        for needle in &deleting {
            assert!(
                !rest.contains(needle.as_str()),
                "{path} can delete: {needle}"
            );
        }
    }
}

#[test]
fn a_discarded_name_already_in_the_compost_gets_a_suffix() {
    let (store, fs) = vault_with(&[]);
    let first = Leaf::new(runs("Note"));
    LeafRepository::save(&store, &first).expect("save");
    LeafRepository::delete(&store, first.id).expect("discard");
    let second = Leaf::new(runs("Note"));
    LeafRepository::save(&store, &second).expect("save");
    LeafRepository::delete(&store, second.id).expect("discard");
    let files: Vec<String> = fs.files().into_keys().collect();
    assert!(files.contains(&".trash/Note.md".to_string()), "{files:?}");
    assert!(files.contains(&".trash/Note 2.md".to_string()), "{files:?}");
    LeafRepository::restore(&store, second.id).expect("restore");
    assert!(
        fs.files().contains_key("Note.md"),
        "restored under its own name"
    );
}

// ------------------------------------------------------------ § 3

#[test]
fn file_names_follow_titles() {
    let (store, fs) = vault_with(&[]);
    let mut doc = Leaf::new(runs("Titre : option C"));
    LeafRepository::save(&store, &doc).expect("save");
    assert!(fs.files().contains_key("Titre - option C.md"));
    assert_eq!(
        LeafRepository::load(&store, doc.id).expect("load").title,
        doc.title
    );
    // A change of case only renames the file (through a temporary name).
    doc.title = runs("titre : option c");
    LeafRepository::save(&store, &doc).expect("save");
    assert!(fs.files().contains_key("titre - option c.md"));
    assert!(!fs.files().contains_key("Titre - option C.md"));
    // A shelf takes the suffix next to a leaf of the same name (§ 2.2).
    let shelf = ShelfRepository::create(&store, "titre - option c", None).expect("shelf");
    assert_eq!(
        store.shelf_path(shelf.id).expect("path").as_deref(),
        Some("titre - option c 2")
    );
    assert_eq!(
        ShelfRepository::get(&store, shelf.id).expect("get").name,
        "titre - option c"
    );
}

// ------------------------------------------------------------ § 5.4

#[test]
fn renaming_a_leaf_rewrites_the_links_to_it() {
    let (store, fs) = vault_with(&[]);
    let target = Leaf::new(runs("Cible"));
    LeafRepository::save(&store, &target).expect("save");
    let mut source = Leaf::new(runs("Source"));
    let mut paragraph = runs("Voir ");
    paragraph.extend(link("Cible", target.id));
    source.add_block(BlockContent::Text(paragraph));
    let mut aliased = runs("Et ");
    aliased.extend(link("la page", target.id));
    source.add_block(BlockContent::Text(aliased));
    source.add_block(BlockContent::Text(runs("Un autre paragraphe.")));
    LeafRepository::save(&store, &source).expect("save");
    assert!(read(&fs, "Source.md").contains("[[Cible]]"));

    let mut renamed = LeafRepository::load(&store, target.id).expect("load");
    renamed.title = runs("Nouvelle cible");
    LeafRepository::save(&store, &renamed).expect("rename");
    let text = read(&fs, "Source.md");
    // As Obsidian does: a link without alias shows the target's name, so
    // it follows the rename instead of gaining an alias.
    assert!(text.contains("Voir [[Nouvelle cible]]"), "{text}");
    assert!(text.contains("Et [[Nouvelle cible|la page]]"), "{text}");
    assert!(text.contains("Un autre paragraphe."));
    let reloaded = LeafRepository::load(&store, source.id).expect("load");
    let mut expected = runs("Voir ");
    expected.extend(link("Nouvelle cible", target.id));
    assert_eq!(reloaded.blocks[0].content, BlockContent::Text(expected));
}

#[test]
fn a_file_moved_outside_the_app_is_found_by_its_id() {
    let (store, fs) = vault_with(&[]);
    let doc = Leaf::new(runs("Errante"));
    LeafRepository::save(&store, &doc).expect("save");
    fs.rename("Errante.md", "Ailleurs/Errante.md")
        .expect("move outside");
    let loaded = LeafRepository::load(&store, doc.id).expect("found again");
    assert_eq!(loaded.id, doc.id);
    assert_eq!(
        store.leaf_path(doc.id).expect("path").as_deref(),
        Some("Ailleurs/Errante.md")
    );
    assert!(loaded.shelf_id.is_some(), "the folder is a shelf");
}

// ------------------------------------------------------------ § 9, § 17

fn sample_book() -> (Book, Uuid) {
    let mut book = Book::new(
        runs("Lectures"),
        vec![
            Property::new("Titre", PropertyType::Title),
            Property::new("Statut", PropertyType::Selection(vec!["Lu".into()])),
        ],
    );
    let statut = book.properties[1].id;
    book.entries.push(Entry::new(HashMap::from([
        (book.properties[0].id, PropertyValue::Title(runs("Dune"))),
        (statut, PropertyValue::Selection(Some("Lu".into()))),
    ])));
    (book, statut)
}

#[test]
fn a_base_is_written_only_when_its_meaning_changes() {
    let (store, fs) = vault_with(&[]);
    let (book, _) = sample_book();
    BookRepository::save(&store, &book).expect("save");
    fs.clear_writes();
    let loaded = BookRepository::load(&store, book.id).expect("load");
    BookRepository::save(&store, &loaded).expect("save unchanged");
    assert!(fs.writes().is_empty(), "{:?}", fs.writes());

    // Obsidian re-quotes and reorders the file: same meaning, no write.
    let text = read(&fs, "Lectures/Lectures.base");
    let reworded = text.replace("name: List", "name: \"List\"");
    fs.write_atomic("Lectures/Lectures.base", &reworded)
        .expect("edit");
    fs.clear_writes();
    BookRepository::save(&store, &loaded).expect("save");
    assert!(fs.writes().is_empty(), "{:?}", fs.writes());

    let mut retitled = loaded.clone();
    retitled.icon = Some("📚".into());
    BookRepository::save(&store, &retitled).expect("save");
    assert_eq!(fs.writes(), vec!["Lectures/Lectures.base".to_string()]);
}

#[test]
fn a_column_rename_interrupted_is_finished_at_the_next_index() {
    let (store, fs) = vault_with(&[]);
    let (book, statut) = sample_book();
    BookRepository::save(&store, &book).expect("save");
    // Interrupted after step 1 of § 9.7: the `.base` says `État`, marked
    // `renamed_from: Statut`, and the row still carries `Statut`.
    let base = read(&fs, "Lectures/Lectures.base");
    let marked = base.replacen("name: Statut", "name: État\n      renamed_from: Statut", 1);
    fs.write_atomic("Lectures/Lectures.base", &marked)
        .expect("interrupt");
    assert!(read(&fs, "Lectures/Dune.md").contains("Statut: Lu"));

    store.rebuild_index().expect("rebuild finishes the rename");
    let row = read(&fs, "Lectures/Dune.md");
    assert!(row.contains("État: Lu") && !row.contains("Statut"), "{row}");
    assert!(!read(&fs, "Lectures/Lectures.base").contains("renamed_from"));
    let loaded = BookRepository::load(&store, book.id).expect("load");
    assert_eq!(
        loaded.entries[0].values.get(&statut),
        Some(&PropertyValue::Selection(Some("Lu".into())))
    );
}

#[test]
fn a_reserved_column_name_is_refused() {
    let (store, _) = vault_with(&[]);
    let book = Book::new(
        runs("Livre"),
        vec![Property::new("created", PropertyType::Date)],
    );
    assert!(matches!(
        BookRepository::save(&store, &book),
        Err(PinkhaError::InvalidOperation(_))
    ));
}

#[test]
fn a_row_dropped_from_its_book_becomes_a_loose_leaf() {
    let (store, fs) = vault_with(&[]);
    let (mut book, _) = sample_book();
    BookRepository::save(&store, &book).expect("save");
    book.entries.clear();
    BookRepository::save(&store, &book).expect("save");
    assert!(
        fs.files().contains_key("Dune.md"),
        "{:?}",
        fs.files().keys()
    );
}

#[test]
fn search_reads_the_index() {
    let (store, _) = vault_with(&[("Une.md", "Le désert d'Arrakis.\n"), ("Deux.md", "Rien.\n")]);
    let hits = store.search_leaves("desert").expect("search");
    assert_eq!(hits.len(), 1);
    assert_eq!(plain(&hits[0].title), "Une");
}

#[test]
fn verse_passages_are_cached_beside_the_vault() {
    use crate::domain::verse::VersePassage;
    let (store, fs) = vault_with(&[]);
    let mut doc = Leaf::new(runs("Verset"));
    let passage = VersePassage {
        book_title: "Bereshit".into(),
        book_french: None,
        unit_number: 1,
        verses: vec![],
        fingerprint: "abc".into(),
    };
    doc.add_block(BlockContent::Verse {
        reference: "bereshit/bereshit-1?v=1".into(),
        passage: Some(passage.clone()),
    });
    LeafRepository::save(&store, &doc).expect("save");
    assert!(
        fs.files()
            .keys()
            .any(|p| p.starts_with(".pinkha/passages/"))
    );
    let loaded = LeafRepository::load(&store, doc.id).expect("load");
    assert_eq!(
        loaded.blocks[0].content,
        BlockContent::Verse {
            reference: "bereshit/bereshit-1?v=1".into(),
            passage: Some(passage),
        }
    );
}

#[test]
fn a_shelf_cannot_move_into_itself() {
    let (store, _) = vault_with(&[]);
    let a = ShelfRepository::create(&store, "A", None).expect("a");
    let b = ShelfRepository::create(&store, "B", Some(a.id)).expect("b");
    assert!(matches!(
        ShelfRepository::move_shelf(&store, a.id, Some(b.id)),
        Err(PinkhaError::InvalidOperation(_))
    ));
}

#[test]
fn moving_a_leaf_into_an_unknown_shelf_is_refused() {
    let (store, _) = vault_with(&[]);
    let doc = Leaf::new(runs("Seule"));
    LeafRepository::save(&store, &doc).expect("save");
    assert!(matches!(
        LeafRepository::move_to_shelf(&store, doc.id, Some(Uuid::new_v4())),
        Err(PinkhaError::NotFound(_))
    ));
}

#[test]
fn helpers_extract_text_and_links() {
    let target = Uuid::new_v4();
    let mut block = crate::domain::leaf::Block::new(BlockContent::Text(link("x", target)));
    block
        .children
        .push(crate::domain::leaf::Block::new(BlockContent::Code {
            language: String::new(),
            text: "code".into(),
        }));
    let blocks = vec![
        block,
        crate::domain::leaf::Block::new(BlockContent::Leaf { id: target }),
    ];
    let mut targets = vec![];
    link_targets(&blocks, &mut targets);
    assert_eq!(targets, vec![target]);
    assert_eq!(body_text(&blocks), "x\ncode\n");
    assert_eq!(fingerprint("a"), fingerprint("a"));
    assert_ne!(fingerprint("a"), fingerprint("b"));
    assert!(time_text(None).starts_with("20"));
}

#[test]
fn a_leaf_bound_to_a_book_moves_into_its_folder_and_leaves_with_its_row() {
    use crate::infrastructure::no_op_unit_of_work::NoOpUnitOfWork;
    let (store, fs) = vault_with(&[]);
    let uow = NoOpUnitOfWork::new(&store, &store, &store);
    let shelf = ShelfRepository::create(&store, "Rayon", None).expect("shelf");
    let mut doc = Leaf::new(runs("Dune"));
    doc.shelf_id = Some(shelf.id);
    LeafRepository::save(&store, &doc).expect("save");
    let (book, _) = sample_book();
    BookRepository::save(&store, &book).expect("book");
    crate::application::use_cases::bind_leaf_to_book(&uow, book.id, doc.id, HashMap::new())
        .expect("bind");
    assert_eq!(
        store.leaf_path(doc.id).expect("path").as_deref(),
        Some("Lectures/Dune 2.md"),
        "{:?}",
        fs.files().keys()
    );
    assert_eq!(
        LeafRepository::load(&store, doc.id).expect("load").shelf_id,
        None
    );
    let row = |deleted: bool| {
        BookRepository::load(&store, book.id)
            .expect("book")
            .entries
            .into_iter()
            .find(|e| e.leaf_id == Some(doc.id))
            .is_some_and(|e| e.deleted_at.is_some() == deleted)
    };
    assert!(row(false));
    // One file: discarding the leaf discards the row.
    LeafRepository::delete(&store, doc.id).expect("discard");
    assert!(row(true));
}

// ------------------------------------------------------------ § 9.4 bis, § 17

#[test]
fn reordering_books_rewrites_only_the_bases_whose_order_changes() {
    let fs = Arc::new(MemoryFileSystem::new());
    let store = open(&fs);
    let make = |name: &str| Book::new(runs(name), vec![Property::new("Name", PropertyType::Title)]);
    let (a, b, c) = (make("Alpha"), make("Beta"), make("Gamma"));
    for book in [&a, &b, &c] {
        BookRepository::save(&store, book).expect("save");
    }
    BookRepository::set_manual_order(&store, &[a.id, b.id, c.id]).expect("first order");
    assert!(read(&fs, "Beta/Beta.base").contains("order: 1"));

    fs.clear_writes();
    BookRepository::set_manual_order(&store, &[a.id, c.id, b.id]).expect("reorder");
    let writes = fs.writes();
    assert!(writes.iter().any(|p| p == "Beta/Beta.base"), "{writes:?}");
    assert!(writes.iter().any(|p| p == "Gamma/Gamma.base"), "{writes:?}");
    assert!(
        !writes.iter().any(|p| p == "Alpha/Alpha.base"),
        "{writes:?}"
    );

    fs.clear_writes();
    BookRepository::set_manual_order(&store, &[a.id, c.id, b.id]).expect("same order");
    assert!(fs.writes().is_empty());

    // The order lives in the files: a fresh index reads it back.
    let reopened = open(&fs);
    let order = |id: Uuid| {
        reopened
            .list_meta()
            .expect("list")
            .into_iter()
            .find(|m| m.id == id)
            .and_then(|m| m.manual_order)
    };
    assert_eq!(
        (order(a.id), order(c.id), order(b.id)),
        (Some(0), Some(1), Some(2))
    );
    assert_eq!(
        BookRepository::load(&reopened, b.id)
            .expect("load")
            .manual_order,
        Some(2)
    );
}

#[test]
fn a_vault_reads_the_tags_of_the_property_and_of_the_text() {
    let (store, _fs) = vault_with(&[
        (
            "A.md",
            "---\ntags:\n  - recipe\n  - Cooking/quick\n---\n\nText #idea.\n",
        ),
        (
            "B.md",
            "---\ntags: recipe, 2024\n---\n\n\\#typed-in-pinkha `#code`\n",
        ),
    ]);
    let mut tags = LeafRepository::tags_by_leaf(&store).expect("tags");
    tags.sort_by_key(|(_, tags)| tags[1] != "2024");
    let tags: Vec<Vec<String>> = tags.into_iter().map(|(_, tags)| tags).collect();
    assert_eq!(tags[0], ["recipe", "2024", "typed-in-pinkha"]);
    assert_eq!(tags[1], ["recipe", "Cooking/quick", "idea"]);
}

/// The file is changed behind the index: a search that read it would miss.
#[test]
fn searching_the_text_opens_no_file_and_gives_the_ids_the_app_holds() {
    let (store, fs) = vault_with(&[("Rien.md", "Autre chose.\n")]);
    let mut doc = Leaf::new(runs("Une"));
    doc.add_block(BlockContent::Text(runs("Le désert d'Arrakis.")));
    LeafRepository::save(&store, &doc).expect("save");
    let held = LeafRepository::load(&store, doc.id).expect("load").blocks[0].id;
    let path = store.leaf_path(doc.id).expect("path").expect("indexed");
    fs.write_atomic(&path, "Autre chose.\n").expect("write");

    let query = crate::application::text_fold::Query::new("desert");
    let found = store.block_texts_for(&query).expect("search");

    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, doc.id);
    assert_eq!(found[0].1[0].block_id, held);
}
