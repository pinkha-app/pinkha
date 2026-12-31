//! The incremental index (PHASE-2-VAULT-APP § 7.1): what a refresh reads,
//! and what it leaves alone. Its equality with a full rebuild is the
//! property test `tests/integration_vault_refresh.rs`.

use std::sync::Arc;

use chrono::FixedOffset;

use super::refresh::indexed;
use super::*;
use crate::application::repository::LeafRepository;
use crate::application::shelf_repository::ShelfRepository;
use crate::domain::leaf::Leaf;

fn runs(text: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: text.into(),
        styles: vec![],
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

fn title(store: &MarkdownVaultStore, id: Uuid) -> String {
    plain(&LeafRepository::load_meta(store, id).expect("meta").title)
}

#[test]
fn the_index_follows_leaves_bases_shelf_files_and_the_compost_only() {
    use EntryKind::{Dir, File};
    for (path, kind, wanted) in [
        ("Note.md", File, true),
        ("S/T/Note.md", File, true),
        ("S", Dir, true),
        ("Livres/Livres.base", File, true),
        ("S/.pinkha.yaml", File, true),
        (".pinkha.yaml", File, false),
        ("S/image.png", File, false),
        ("S/.hidden.md", File, false),
        (".obsidian/app.json", File, false),
        (".obsidian", Dir, false),
        (".pinkha/passages/x.json", File, false),
        ("_assets/x.png", File, false),
        ("_assets", Dir, false),
        ("S/_assets", Dir, true),
        (".trash", Dir, true),
        (".trash/S/.pinkha.yaml", File, true),
        (".trash/image.png", File, true),
        ("", Dir, false),
    ] {
        assert_eq!(indexed(path, kind), wanted, "{path}");
    }
}

#[test]
fn a_refresh_reads_what_changed_and_nothing_else() {
    let fs = Arc::new(MemoryFileSystem::new());
    fs.write_externally("Pain.md", "Farine.\n").expect("seed");
    fs.write_externally("Notes/Levain.md", "Voir [[Brioche]].\n")
        .expect("seed");
    let store = open(&fs);
    assert!(store.refresh(None).expect("refresh").is_empty());

    // A note appears elsewhere: the one that missed its name resolves now.
    fs.write_externally("Brioche.md", "Beurre.\n")
        .expect("brioche");
    let touched = store.refresh(None).expect("refresh");
    let ids: Vec<String> = touched.iter().map(|id| title(&store, *id)).collect();
    assert!(ids.contains(&"Brioche".to_string()), "{ids:?}");
    assert!(ids.contains(&"Levain".to_string()), "relinked: {ids:?}");
    assert!(!ids.contains(&"Pain".to_string()), "{ids:?}");
    let levain = touched
        .iter()
        .find(|id| title(&store, **id) == "Levain")
        .copied()
        .expect("levain");
    let brioche = touched
        .iter()
        .find(|id| title(&store, **id) == "Brioche")
        .copied()
        .expect("brioche");
    let links = store
        .with(|v| v.index.sources_linking_to(&[brioche]))
        .expect("links");
    assert_eq!(links, vec![levain]);

    // It goes away again: the link no longer resolves, and says so.
    fs.take_externally("Brioche.md").expect("gone");
    store.refresh(None).expect("refresh");
    assert!(
        store
            .with(|v| v.index.sources_linking_to(&[brioche]))
            .expect("links")
            .is_empty()
    );
    assert_eq!(
        store
            .with(|v| v.index.unresolved_of(levain))
            .expect("names"),
        vec!["brioche".to_string()]
    );
    assert!(fs.writes().is_empty(), "a refresh writes nothing");
}

#[test]
fn what_pinkha_wrote_is_not_news_at_the_next_refresh() {
    let (store, fs) = MarkdownVaultStore::in_memory().expect("store");
    let shelf = ShelfRepository::create(&store, "Cuisine", None).expect("shelf");
    let mut leaf = Leaf::new(runs("Pain"));
    leaf.shelf_id = Some(shelf.id);
    LeafRepository::save(&store, &leaf).expect("save");
    LeafRepository::move_to_shelf(&store, leaf.id, None).expect("unshelve");
    LeafRepository::move_to_shelf(&store, leaf.id, Some(shelf.id)).expect("shelve");
    // The store knows the bytes it wrote; their dates come with the refresh.
    assert!(store.refresh(None).expect("refresh").is_empty());
    assert!(store.refresh(None).expect("refresh").is_empty());
    // An edit made elsewhere is news.
    let path = store.leaf_path(leaf.id).expect("path").expect("indexed");
    let text = fs.read(&path).expect("text");
    fs.write_externally(&path, &format!("{text}\nAutre texte.\n"))
        .expect("edit");
    assert_eq!(store.refresh(None).expect("refresh"), vec![leaf.id]);
}

#[test]
fn a_refresh_of_one_folder_leaves_the_rest_alone() {
    let fs = Arc::new(MemoryFileSystem::new());
    fs.write_externally("A/Un.md", "Un.\n").expect("seed");
    fs.write_externally("B/Deux.md", "Deux.\n").expect("seed");
    let store = open(&fs);
    fs.write_externally("A/Trois.md", "Trois.\n").expect("a");
    fs.write_externally("B/Quatre.md", "Quatre.\n").expect("b");
    let touched = store.refresh(Some(&["A".to_string()])).expect("refresh A");
    assert_eq!(touched.len(), 1);
    assert_eq!(title(&store, touched[0]), "Trois");
    assert_eq!(LeafRepository::list(&store).expect("list").len(), 3);
    // A file named by the host is read whatever its date says.
    let touched = store
        .refresh(Some(&["B/Quatre.md".to_string()]))
        .expect("refresh file");
    assert_eq!(touched.len(), 1);
    assert_eq!(LeafRepository::list(&store).expect("list").len(), 4);
    // A path that does not exist (any more) is simply nothing.
    assert!(
        store
            .refresh(Some(&["Nulle part".to_string()]))
            .expect("refresh")
            .is_empty()
    );
}

#[test]
fn a_large_change_is_a_rebuild() {
    let fs = Arc::new(MemoryFileSystem::new());
    for i in 0..10 {
        fs.write_externally(&format!("Note {i}.md"), "x\n")
            .expect("seed");
    }
    let store = open(&fs);
    for i in 0..100 {
        fs.write_externally(&format!("S/Neuve {i}.md"), "y\n")
            .expect("many");
    }
    let touched = store.refresh(None).expect("refresh");
    assert_eq!(touched.len(), 110, "a rebuild names every leaf");
    assert_eq!(LeafRepository::list(&store).expect("list").len(), 110);
}

#[test]
fn a_copied_shelf_or_book_folder_gets_a_provisional_id() {
    let (store, fs) = MarkdownVaultStore::in_memory().expect("store");
    let shelf = ShelfRepository::create(&store, "Cuisine", None).expect("shelf");
    let text = fs.read("Cuisine/.pinkha.yaml").expect("shelf file");
    fs.write_externally("Cuisine 2/.pinkha.yaml", &text)
        .expect("copy");
    store.rebuild_index().expect("rebuild");
    let shelves = ShelfRepository::list(&store).expect("shelves");
    assert_eq!(shelves.len(), 2);
    assert!(shelves.iter().any(|s| s.id == shelf.id));
    let copy = store
        .with(|v| v.index.shelf_at("Cuisine 2"))
        .expect("index")
        .expect("copy indexed");
    assert_ne!(copy.id, shelf.id);
    assert_eq!(copy.claimed_id, Some(shelf.id));
    assert!(!copy.has_file);
}

/// On disk, because a version only matters to an index that outlives its
/// store. (Behind `cfg(test)`: the cleanup is the one removal a test may make.)
#[cfg(test)]
mod on_disk {
    use super::*;

    #[test]
    fn an_index_of_another_version_is_rebuilt_and_one_of_this_version_refreshed() {
        let dir = std::env::temp_dir().join(format!("pinkha-index-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        let index = dir.join("index.db");
        let index = index.to_string_lossy().into_owned();
        let fs = Arc::new(MemoryFileSystem::new());
        fs.write_externally("Pain.md", "Farine.\n").expect("seed");
        let open_at = |path: &str| {
            MarkdownVaultStore::open(
                fs.clone(),
                path,
                Box::new(FixedOffset::east_opt(3600).expect("offset")),
            )
            .expect("open")
        };
        drop(open_at(&index));
        // Reopened: the index is current, nothing to read.
        fs.write_externally("Levain.md", "Levain.\n").expect("new");
        let store = open_at(&index);
        assert_eq!(LeafRepository::list(&store).expect("list").len(), 2);
        let version = store.with(|v| v.index.version()).expect("version");
        assert_eq!(version, index::INDEX_VERSION);
        // An older index: rebuilt from the files.
        store.with(|v| v.index.set_version(1)).expect("downgrade");
        drop(store);
        let store = open_at(&index);
        assert_eq!(LeafRepository::list(&store).expect("list").len(), 2);
        assert_eq!(
            store.with(|v| v.index.version()).expect("version"),
            index::INDEX_VERSION
        );
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// PHASE-2-VAULT-APP § 10, decision 4: a cache never travels through
/// iCloud. Opened with the app's caches, the verse passages go there and
/// the vault holds no `.pinkha/` at all.
#[test]
fn verse_passages_go_to_the_apps_caches_not_to_the_vault() {
    use crate::domain::verse::VersePassage;
    let fs = Arc::new(MemoryFileSystem::new());
    let cache = Arc::new(MemoryFileSystem::new());
    let store = MarkdownVaultStore::open_with_cache(
        fs.clone(),
        ":memory:",
        Box::new(FixedOffset::east_opt(3600).expect("offset")),
        Some(cache.clone()),
    )
    .expect("open");
    let passage = VersePassage {
        book_title: "Bereshit".into(),
        book_french: None,
        unit_number: 1,
        verses: vec![],
        fingerprint: "abc".into(),
    };
    let mut doc = Leaf::new(runs("Verset"));
    doc.add_block(BlockContent::Verse {
        reference: "bereshit/bereshit-1?v=1".into(),
        passage: Some(passage.clone()),
    });
    LeafRepository::save(&store, &doc).expect("save");
    assert!(fs.files().keys().all(|p| !p.starts_with(".pinkha")));
    assert!(cache.files().keys().any(|p| p.starts_with("passages/")));
    let loaded = LeafRepository::load(&store, doc.id).expect("load");
    assert_eq!(
        loaded.blocks[0].content,
        BlockContent::Verse {
            reference: "bereshit/bereshit-1?v=1".into(),
            passage: Some(passage),
        }
    );
}

/// While a refresh waits for iCloud it holds the index. The app draws its
/// lists from the main thread: they answer from the last committed state.
#[test]
fn the_lists_do_not_wait_for_a_refresh_under_way() {
    use crate::application::book_repository::BookRepository;
    let dir = std::env::temp_dir().join(format!("pinkha-reader-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).expect("dir");
    let fs = Arc::new(MemoryFileSystem::new());
    let store = MarkdownVaultStore::open(
        fs,
        dir.join("index.db").to_str().expect("path"),
        Box::new(FixedOffset::east_opt(3600).expect("offset")),
    )
    .expect("open");
    let leaf = Leaf::new(runs("Listed"));
    let id = leaf.id;
    LeafRepository::save(&store, &leaf).expect("save");

    let refresh = store.index.lock().expect("index");
    let (done, answered) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let store = &store;
        scope.spawn(move || {
            let leaves = LeafRepository::list(store).expect("leaves");
            BookRepository::list_meta(store).expect("books");
            ShelfRepository::list(store).expect("shelves");
            store.list_by_shelf(None).expect("root");
            store.unavailable_leaves().expect("placeholders");
            store.conflicted_leaves().expect("conflicts");
            store.search_leaves("listed").expect("search");
            assert!(store.leaf_path(id).expect("path").is_some());
            let opened = store.load_for_editing(id).expect("leaf");
            assert_eq!(plain(&opened.title), "Listed");
            let _ = done.send(leaves);
        });
        let leaves = answered.recv_timeout(std::time::Duration::from_secs(5));
        // Released before the assertion: a reader still waiting must end.
        drop(refresh);
        assert_eq!(
            leaves.expect("the lists waited for the refresh")[0].id,
            id,
            "a finished write is seen at once"
        );
    });
    let _ = std::fs::remove_dir_all(&dir);
}
