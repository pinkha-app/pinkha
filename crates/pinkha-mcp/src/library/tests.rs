//! One test (or more) per tool, on a copy of the sample vault
//! (`utilities/docs/vault-samples/`) in a temporary folder.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::*;

const LEVAIN: &str = "3fd86dc0-0000-4980-9fd5-113652a3e16f";
const PAIN: &str = "2225fe1c-fc73-4f81-8ecf-77d23b6e4a90";
const RECETTES: &str = "9cf40adb-cfe5-4883-b832-0b02d97529e6";
const LECTURES: &str = "a6bb40cb-0000-4db1-aa74-bb571c1fe1db";
/// A leaf in the Compost: `.trash/Recettes/Ancienne recette.md`.
const COMPOSTED: &str = "9a6d1936-0000-43db-a470-c78de0d8aac8";

struct TempDir(PathBuf);

impl TempDir {
    fn empty() -> Self {
        let dir = std::env::temp_dir().join(format!("pinkha-mcp-unit-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    fn sample_vault() -> Self {
        let dir = Self::empty();
        copy_dir(&samples(), &dir.0);
        dir
    }

    /// Every file under the folder, path → bytes.
    fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
            for entry in std::fs::read_dir(dir).expect("dir").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, root, out);
                } else {
                    let key = path.strip_prefix(root).expect("inside");
                    out.insert(
                        key.to_string_lossy().into_owned(),
                        std::fs::read(&path).expect("file"),
                    );
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.0, &self.0, &mut out);
        out
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn samples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../utilities/docs/vault-samples")
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("folder");
    for entry in std::fs::read_dir(from).expect("samples").flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).expect("copy");
        }
    }
}

/// A library on a copy of the samples; the cache folder lives as long as it.
struct Fixture {
    vault: TempDir,
    _cache: TempDir,
    library: Library,
}

fn open(writable: bool) -> Fixture {
    let vault = TempDir::sample_vault();
    let cache = TempDir::empty();
    let disk = StdFileSystem::with_trash_folder(&vault.0, cache.0.join("trash"));
    let files: Arc<dyn VaultFileSystem> = if writable {
        Arc::new(disk)
    } else {
        Arc::new(ReadOnlyFileSystem::new(disk))
    };
    let library = Library::open_on(
        files,
        &cache.0.join("index.sqlite"),
        Some(Arc::new(StdFileSystem::new(cache.0.join("cache")))),
        writable,
    )
    .expect("open the sample vault");
    Fixture {
        vault,
        _cache: cache,
        library,
    }
}

fn titles(leaves: &[LeafSummary]) -> Vec<&str> {
    leaves.iter().map(|l| l.title.as_str()).collect()
}

// ── search ──────────────────────────────────────────────────────────────────

#[test]
fn search_finds_titles_and_text_without_listing_a_leaf_twice() {
    let f = open(false);
    let found = f.library.search("levain", None).expect("search");
    assert_eq!(titles(&found.leaves_by_title), ["Levain"]);
    assert_eq!(
        found.leaves_by_title[0].path.as_deref(),
        Some("Recettes/Pain/Levain.md")
    );
    let content: Vec<&str> = found
        .leaves_by_content
        .iter()
        .map(|h| h.leaf.title.as_str())
        .collect();
    assert!(content.contains(&"Pain"), "{content:?}");
    assert!(!content.contains(&"Levain"), "a title hit is not repeated");
    assert!(
        found.leaves_by_content[0]
            .snippet
            .to_lowercase()
            .contains("levain")
    );
}

#[test]
fn search_folds_accents_and_finds_books_and_shelves() {
    let f = open(false);
    let books = f.library.search("lectures", None).expect("search");
    assert!(books.books.iter().any(|b| b.id == LECTURES));
    let shelves = f.library.search("récettes", None).expect("search");
    assert!(shelves.shelves.iter().any(|s| s.id == RECETTES));
}

#[test]
fn search_cuts_at_the_limit_and_refuses_an_empty_query() {
    let f = open(false);
    let found = f.library.search("option", Some(2)).expect("search");
    assert_eq!(found.leaves_by_title.len(), 2);
    assert!(f.library.search("   ", None).is_err());
    assert!(
        f.library
            .search("nothing-like-this-anywhere", None)
            .expect("search")
            .leaves_by_title
            .is_empty()
    );
}

// ── list_shelves / list_books ───────────────────────────────────────────────

#[test]
fn list_shelves_gives_each_folder_with_its_path() {
    let f = open(false);
    let shelves = f.library.list_shelves().expect("shelves").shelves;
    let recettes = shelves.iter().find(|s| s.id == RECETTES).expect("Recettes");
    assert_eq!(recettes.name, "Recettes");
    assert_eq!(recettes.path.as_deref(), Some("Recettes"));
    assert_eq!(recettes.parent_id, None);
}

#[test]
fn list_books_gives_both_sample_books() {
    let f = open(false);
    let books = f.library.list_books().expect("books").books;
    let mut names: Vec<&str> = books.iter().map(|b| b.title.as_str()).collect();
    names.sort();
    assert_eq!(names, ["Auteurs", "Lectures"]);
    assert!(books.iter().all(|b| b.path.is_some()));
}

// ── list_leaves / recent_leaves ─────────────────────────────────────────────

#[test]
fn list_leaves_gives_the_root_or_a_shelf() {
    let f = open(false);
    let root = f.library.list_leaves(None, Some(MAX_LIMIT)).expect("root");
    assert!(titles(&root.leaves).contains(&"Tous les blocs"));
    assert!(
        !titles(&root.leaves).contains(&"Pain"),
        "Pain lives in Recettes"
    );
    assert!(
        !titles(&root.leaves).contains(&"Ancienne recette"),
        "the Compost is not listed"
    );
    assert_eq!(root.total, root.leaves.len());

    let shelf = f.library.list_leaves(Some(RECETTES), None).expect("shelf");
    assert!(titles(&shelf.leaves).contains(&"Pain"));
}

#[test]
fn list_leaves_cuts_at_the_limit_and_names_a_bad_shelf() {
    let f = open(false);
    let cut = f.library.list_leaves(None, Some(3)).expect("cut");
    assert_eq!(cut.leaves.len(), 3);
    assert!(cut.total > 3);
    assert!(
        f.library
            .list_leaves(Some("not-a-uuid"), None)
            .expect_err("bad id")
            .0
            .contains("not an id")
    );
    let unknown = Uuid::new_v4().to_string();
    assert!(
        f.library
            .list_leaves(Some(&unknown), None)
            .expect_err("unknown")
            .0
            .contains(&unknown)
    );
}

#[test]
fn recent_leaves_are_newest_first() {
    let f = open(false);
    let recent = f.library.recent_leaves(Some(5)).expect("recent");
    assert_eq!(recent.leaves.len(), 5);
    let dates: Vec<&str> = recent
        .leaves
        .iter()
        .map(|l| l.updated_at.as_str())
        .collect();
    let mut sorted = dates.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    assert_eq!(dates, sorted);
    assert_eq!(
        f.library.recent_leaves(None).expect("default").leaves.len(),
        10
    );
}

// ── read_leaf ───────────────────────────────────────────────────────────────

#[test]
fn read_leaf_gives_the_file_byte_for_byte() {
    let f = open(false);
    let leaf = f.library.read_leaf(LEVAIN).expect("read");
    let on_disk = std::fs::read(f.vault.0.join("Recettes/Pain/Levain.md")).expect("file");
    assert_eq!(leaf.markdown.as_bytes(), on_disk.as_slice());
    assert_eq!(leaf.fingerprint, Fingerprint::of(&on_disk).into_string());
    assert_eq!(leaf.title, "Levain");
    assert_eq!(leaf.path, "Recettes/Pain/Levain.md");
}

#[test]
fn read_leaf_refuses_the_compost_and_bad_ids() {
    let f = open(false);
    assert!(f.library.read_leaf(COMPOSTED).is_err());
    assert!(
        f.library
            .read_leaf("nope")
            .expect_err("bad")
            .0
            .contains("not an id")
    );
    let unknown = Uuid::new_v4().to_string();
    assert!(
        f.library
            .read_leaf(&unknown)
            .expect_err("unknown")
            .0
            .contains(&unknown)
    );
}

// ── query_book ──────────────────────────────────────────────────────────────

#[test]
fn query_book_gives_rows_with_named_values() {
    let f = open(false);
    let rows = f.library.query_book(LECTURES, None, None).expect("query");
    assert_eq!(rows.book.title, "Lectures");
    assert_eq!(rows.total, 3);
    assert_eq!(rows.rows.len(), 3);
    assert_eq!(rows.view.as_ref().map(|v| v.name.as_str()), Some("Tous"));
    assert!(rows.views.len() >= 2);
    assert!(
        rows.properties
            .iter()
            .any(|p| p.name == "Statut" && p.kind == "select")
    );
    let dune = rows
        .rows
        .iter()
        .find(|r| r.values.get("Titre") == Some(&json!("Dune")))
        .expect("Dune");
    assert_eq!(dune.path.as_deref(), Some("Lectures/Dune.md"));
    assert_eq!(dune.values.get("Pages"), Some(&json!(412.0)));
    assert_eq!(dune.values.get("Genres"), Some(&json!(["SF"])));
    // A relation names the rows it points to.
    let authors = dune.values.get("Auteur").expect("Auteur");
    assert_eq!(authors[0]["title"], json!("Frank Herbert"));
    // The row's leaf reads like any other.
    let leaf_id = dune.leaf_id.as_deref().expect("leaf");
    let leaf = f.library.read_leaf(leaf_id).expect("read");
    assert_eq!(leaf.title, "Dune");
    assert!(leaf.markdown.contains("Statut: Lu"), "{}", leaf.markdown);
}

#[test]
fn query_book_applies_a_named_view_and_the_limit() {
    let f = open(false);
    let all = f.library.query_book(LECTURES, None, None).expect("all");
    let to_read = all.views.iter().find(|v| v.name == "À lire").expect("view");
    let filtered = f
        .library
        .query_book(LECTURES, Some(&to_read.id), None)
        .expect("filtered");
    assert!(filtered.total < all.total);
    assert!(
        filtered
            .rows
            .iter()
            .all(|r| r.values.get("Statut") == Some(&json!("À lire")))
    );
    assert_eq!(
        f.library
            .query_book(LECTURES, None, Some(1))
            .expect("cut")
            .rows
            .len(),
        1
    );
    let unknown = Uuid::new_v4().to_string();
    assert!(
        f.library
            .query_book(LECTURES, Some(&unknown), None)
            .expect_err("view")
            .0
            .contains("no view")
    );
    assert!(f.library.query_book(&unknown, None, None).is_err());
}

// ── read-only ───────────────────────────────────────────────────────────────

#[test]
fn reading_every_tool_changes_no_file() {
    let f = open(false);
    let before = f.vault.snapshot();
    f.library.search("levain", None).expect("search");
    f.library.list_shelves().expect("shelves");
    f.library.list_books().expect("books");
    f.library.list_leaves(None, None).expect("leaves");
    f.library.recent_leaves(None).expect("recent");
    f.library.read_leaf(LEVAIN).expect("read");
    f.library.query_book(LECTURES, None, None).expect("query");
    assert_eq!(f.vault.snapshot(), before);
}

#[test]
fn a_read_only_library_refuses_writes() {
    let f = open(false);
    assert!(!f.library.writable());
    let before = f.vault.snapshot();
    let fingerprint = f.library.read_leaf(LEVAIN).expect("read").fingerprint;
    assert!(
        f.library
            .create_leaf("New", None, None)
            .expect_err("ro")
            .0
            .contains("--allow-writes")
    );
    assert!(
        f.library
            .append_to_leaf(LEVAIN, "more", &fingerprint)
            .expect_err("ro")
            .0
            .contains("--allow-writes")
    );
    assert_eq!(f.vault.snapshot(), before);
}

// ── create_leaf / append_to_leaf ────────────────────────────────────────────

#[test]
fn create_leaf_writes_a_file_in_its_shelf() {
    let f = open(true);
    let written = f
        .library
        .create_leaf(
            "Brioche",
            Some(RECETTES),
            Some("\n## Ingrédients\n\n- beurre\n"),
        )
        .expect("create");
    assert!(written.path.starts_with("Recettes/"), "{}", written.path);
    let text = std::fs::read_to_string(f.vault.0.join(&written.path)).expect("file");
    assert!(text.contains("## Ingrédients\n\n- beurre"), "{text}");
    assert_eq!(
        written.fingerprint,
        Fingerprint::of(text.as_bytes()).into_string()
    );
    // The next call sees it, parsed like any file.
    let shelf = f.library.list_leaves(Some(RECETTES), None).expect("shelf");
    assert!(titles(&shelf.leaves).contains(&"Brioche"));
    assert_eq!(
        f.library.read_leaf(&written.id).expect("read").markdown,
        text
    );
}

#[test]
fn create_leaf_at_the_root_without_a_body() {
    let f = open(true);
    let written = f
        .library
        .create_leaf("  Idée  ", None, None)
        .expect("create");
    assert!(!written.path.contains('/'));
    let root = f.library.list_leaves(None, Some(MAX_LIMIT)).expect("root");
    assert!(titles(&root.leaves).contains(&"Idée"));
}

#[test]
fn create_leaf_refuses_an_empty_title_or_an_unknown_shelf() {
    let f = open(true);
    let before = f.vault.snapshot();
    assert!(f.library.create_leaf("  ", None, None).is_err());
    let unknown = Uuid::new_v4().to_string();
    assert!(f.library.create_leaf("X", Some(&unknown), None).is_err());
    assert_eq!(f.vault.snapshot(), before);
}

#[test]
fn append_to_leaf_adds_markdown_at_the_end_and_keeps_the_rest() {
    let f = open(true);
    let read = f.library.read_leaf(LEVAIN).expect("read");
    let written = f
        .library
        .append_to_leaf(LEVAIN, "Rafraîchi le **16 décembre**.", &read.fingerprint)
        .expect("append");
    let text = std::fs::read_to_string(f.vault.0.join("Recettes/Pain/Levain.md")).expect("file");
    assert!(text.starts_with(read.markdown.trim_end()), "{text}");
    assert!(
        text.trim_end().ends_with("Rafraîchi le **16 décembre**."),
        "{text}"
    );
    assert_eq!(
        written.fingerprint,
        Fingerprint::of(text.as_bytes()).into_string()
    );
    // Two appends in a row: the second uses the fingerprint the first gave.
    f.library
        .append_to_leaf(LEVAIN, "Encore.", &written.fingerprint)
        .expect("second append");
    // Parsed back as real Markdown: the bold is a style, not asterisks.
    let found = f.library.search("16 décembre", None).expect("search");
    assert!(
        found
            .leaves_by_content
            .iter()
            .any(|h| h.leaf.id == LEVAIN && !h.snippet.contains("**"))
    );
}

#[test]
fn append_to_leaf_refuses_a_file_changed_since_it_was_read() {
    let f = open(true);
    let read = f.library.read_leaf(LEVAIN).expect("read");
    let path = f.vault.0.join("Recettes/Pain/Levain.md");
    let edited = format!("{}\nTyped in Obsidian meanwhile.\n", read.markdown);
    std::fs::write(&path, &edited).expect("edit");
    let error = f
        .library
        .append_to_leaf(LEVAIN, "From Claude.", &read.fingerprint)
        .expect_err("stale");
    assert!(error.0.contains("changed since it was read"), "{error}");
    assert_eq!(std::fs::read_to_string(&path).expect("file"), edited);
}

#[test]
fn append_to_leaf_refuses_a_locked_leaf_empty_text_and_the_compost() {
    let f = open(true);
    let read = f.library.read_leaf(PAIN).expect("read");
    assert!(
        f.library
            .append_to_leaf(PAIN, "\n\n", &read.fingerprint)
            .is_err()
    );
    assert!(
        f.library
            .append_to_leaf(COMPOSTED, "x", &read.fingerprint)
            .is_err()
    );
    use_cases::update_leaf_locked(&f.library.uow(), PAIN.parse().expect("id"), true).expect("lock");
    let locked = f.library.read_leaf(PAIN).expect("read");
    let error = f
        .library
        .append_to_leaf(PAIN, "x", &locked.fingerprint)
        .expect_err("locked");
    assert!(error.0.contains("locked"), "{error}");
}

// ── helpers ─────────────────────────────────────────────────────────────────

#[test]
fn markdown_is_trimmed_and_bounded() {
    assert_eq!(
        checked_markdown("\n\nHello\n\n").expect("ok"),
        Some("Hello".to_string())
    );
    assert_eq!(checked_markdown("  \n ").expect("ok"), None);
    assert!(checked_markdown(&"x".repeat(MAX_MARKDOWN_BYTES + 1)).is_err());
}

#[test]
fn limits_are_clamped() {
    assert_eq!(clamp(None), DEFAULT_LIMIT);
    assert_eq!(clamp(Some(0)), 1);
    assert_eq!(clamp(Some(10_000)), MAX_LIMIT);
}

#[test]
fn cells_become_plain_json() {
    let runs = vec![InlineText {
        content: "Dune".to_string(),
        styles: vec![],
    }];
    assert_eq!(value_json(&PropertyValue::Title(runs)), Some(json!("Dune")));
    assert_eq!(value_json(&PropertyValue::Text(String::new())), None);
    assert_eq!(
        value_json(&PropertyValue::Url("https://x".into())),
        Some(json!("https://x"))
    );
    assert_eq!(value_json(&PropertyValue::Selection(None)), None);
    assert_eq!(
        value_json(&PropertyValue::Checkbox(true)),
        Some(json!(true))
    );
    assert_eq!(value_json(&PropertyValue::Empty), None);
    let id = Uuid::new_v4();
    assert_eq!(
        value_json(&PropertyValue::Relation(vec![id])),
        Some(json!([{ "id": id.to_string() }]))
    );
}

#[test]
fn every_property_kind_has_a_name() {
    let id = Uuid::new_v4();
    let kinds = [
        PropertyType::Title,
        PropertyType::Text,
        PropertyType::Number,
        PropertyType::Selection(vec![]),
        PropertyType::SelectionMultiple(vec![]),
        PropertyType::Date,
        PropertyType::Checkbox,
        PropertyType::Url,
        PropertyType::Relation { book_id: id },
    ];
    let names: Vec<&str> = kinds.iter().map(property_kind).collect();
    assert_eq!(
        names,
        [
            "title",
            "text",
            "number",
            "select",
            "multi_select",
            "date",
            "checkbox",
            "url",
            "relation"
        ]
    );
}

#[test]
fn errors_say_what_to_do() {
    let id = Uuid::new_v4();
    let missing: ToolError = PinkhaError::NotFound(id).into();
    assert!(missing.0.contains(&id.to_string()));
    let ghost: ToolError = PinkhaError::NotDownloaded {
        path: "A.md".to_string(),
    }
    .into();
    assert!(ghost.0.contains("iCloud"), "{ghost}");
    let conflict: ToolError = PinkhaError::Conflict { leaf_id: id }.into();
    assert!(conflict.0.contains("read_leaf"), "{conflict}");
    let io: ToolError = std::io::Error::other("disk").into();
    assert!(io.to_string().contains("disk"));
}
