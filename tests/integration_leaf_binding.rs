//! #542: a leaf and its row have one name, and a leaf is in one book. Every
//! test runs on both backends.

use std::sync::Arc;

use pinkha::PinkhaApi;
use pinkha::ffi::LocalVaultFiles;
use pinkha::infrastructure::vault::store::MemoryFileSystem;
use serde_json::{Value, json};
use uuid::Uuid;

fn on_both_backends(check: impl Fn(&PinkhaApi)) {
    check(&PinkhaApi::new(":memory:".to_string()).expect("classic library"));

    let cache = std::env::temp_dir().join(format!("pinkha-binding-{}", Uuid::new_v4()));
    let vault = PinkhaApi::open_vault(
        Arc::new(LocalVaultFiles::new(MemoryFileSystem::new())),
        ":memory:".to_string(),
        cache.to_string_lossy().into_owned(),
    )
    .expect("vault");
    check(&vault);
    let _ = std::fs::remove_dir_all(&cache);
}

struct TestBook<'a> {
    api: &'a PinkhaApi,
    id: String,
    name: String,
    columns: Vec<(String, String)>,
}

impl<'a> TestBook<'a> {
    /// A book with a Title column and `columns` (name, type as JSON).
    fn new(api: &'a PinkhaApi, title: &str, columns: &[(&str, Value)]) -> Self {
        let id = api.create_book(title.into()).expect("book");
        let add = |name: &str, kind: Value| {
            let column = Uuid::new_v4().to_string();
            let property = json!({ "id": column, "name": name, "type_": kind });
            api.add_property(id.clone(), property.to_string())
                .expect("column");
            column
        };
        let name = add("Name", json!("Title"));
        let columns = columns
            .iter()
            .map(|(name, kind)| (name.to_string(), add(name, kind.clone())))
            .collect();
        Self {
            api,
            id,
            name,
            columns,
        }
    }

    fn column(&self, name: &str) -> &str {
        let found = self.columns.iter().find(|(n, _)| n == name);
        &found.expect("column").1
    }

    /// The live rows, as the book screen reads them.
    fn rows(&self) -> Vec<Value> {
        let book: Value =
            serde_json::from_str(&self.api.get_book_json(self.id.clone()).expect("book"))
                .expect("json");
        let view = book["views"][0]["id"].as_str().expect("view").to_string();
        let rows = self
            .api
            .query_book_json(self.id.clone(), view)
            .expect("query");
        serde_json::from_str(&rows).expect("rows")
    }

    fn names(&self) -> Vec<String> {
        self.rows()
            .iter()
            .map(|row| text(&row["values"][&self.name]["Title"]))
            .collect()
    }

    fn bind(&self, leaf: &str, values: Value) -> String {
        self.api
            .attach_leaf_to_book(self.id.clone(), leaf.into(), values.to_string())
            .expect("bind")
    }

    fn rename_row(&self, row: &str, name: &str) {
        let mut cells = self.row(row)["values"].clone();
        cells[&self.name] = json!({ "Title": [{ "content": name, "styles": [] }] });
        self.api
            .update_entry(self.id.clone(), row.into(), cells.to_string())
            .expect("rename row");
    }

    fn row(&self, id: &str) -> Value {
        let rows = self.rows();
        rows.into_iter().find(|r| r["id"] == id).expect("row")
    }
}

fn text(runs: &Value) -> String {
    runs.as_array()
        .map(|runs| runs.iter().filter_map(|r| r["content"].as_str()).collect())
        .unwrap_or_default()
}

fn leaf(api: &PinkhaApi, title: &str) -> String {
    api.create_leaf(title.into()).expect("leaf")
}

fn title(api: &PinkhaApi, leaf: &str) -> String {
    api.get_leaf_meta(leaf.into()).expect("meta").title_plain
}

fn homes(api: &PinkhaApi, leaf: &str) -> Vec<String> {
    let books = api.books_of_leaf(leaf.into()).expect("books of leaf");
    books.into_iter().map(|b| b.id).collect()
}

#[test]
fn renaming_the_leaf_renames_its_row_and_back() {
    on_both_backends(|api| {
        let book = TestBook::new(api, "Book", &[]);
        let made_here = api
            .create_leaf_in_book(book.id.clone(), "Alpha".into(), "{}".into())
            .expect("leaf in book");
        let bound = leaf(api, "Beta");
        let row = book.bind(&bound, json!({}));
        assert_eq!(book.names(), ["Alpha", "Beta"], "named without a cell");

        api.update_leaf_title(made_here.clone(), "Gamma [1]".into())
            .expect("rename");
        api.update_leaf_title(bound.clone(), "Delta".into())
            .expect("rename");
        assert_eq!(book.names(), ["Gamma [1]", "Delta"]);

        // Search inside the book reads the new names.
        let hits = |query: &str| -> usize {
            let json = api
                .search_book_entries_json(book.id.clone(), query.into())
                .expect("search");
            serde_json::from_str::<Vec<Value>>(&json)
                .expect("hits")
                .len()
        };
        assert_eq!((hits("gamma"), hits("alpha")), (1, 0));

        book.rename_row(&row, "Epsilon [2]");
        assert_eq!(title(api, &bound), "Epsilon [2]");
        assert_eq!(book.names(), ["Gamma [1]", "Epsilon [2]"]);
    });
}

#[test]
fn editing_another_cell_keeps_the_leafs_styled_title() {
    on_both_backends(|api| {
        let book = TestBook::new(api, "Book", &[("Note", json!("Text"))]);
        let id = leaf(api, "**Bold** name");
        let row = book.bind(&id, json!({}));
        let title_json = |api: &PinkhaApi| api.get_leaf_meta(id.clone()).expect("meta").title_json;
        let before = title_json(api);
        assert!(before.contains("Bold\""), "styled: {before}");

        let mut cells = json!({ book.column("Note"): { "Text": "hello" } });
        // The table sends the name back as one plain run.
        cells[&book.name] = json!({ "Title": [{ "content": "Bold name", "styles": [] }] });
        api.update_entry(book.id.clone(), row.clone(), cells.to_string())
            .expect("edit");
        assert_eq!(title_json(api), before);
        assert_eq!(book.names(), ["Bold name"]);
        assert_eq!(
            book.row(&row)["values"][book.column("Note")],
            json!({ "Text": "hello" })
        );
    });
}

#[test]
fn binding_twice_to_a_book_keeps_one_row() {
    on_both_backends(|api| {
        let book = TestBook::new(api, "Book", &[("Note", json!("Text"))]);
        let id = leaf(api, "Alpha");
        assert!(homes(api, &id).is_empty());
        let note = json!({ book.column("Note"): { "Text": "first" } });
        let row = book.bind(&id, note.clone());
        assert_eq!(homes(api, &id), std::slice::from_ref(&book.id));

        let preview = api
            .preview_leaf_binding(book.id.clone(), id.clone())
            .expect("preview");
        assert!(preview.already_bound);
        assert_eq!(book.bind(&id, json!({})), row);
        assert_eq!(book.rows().len(), 1);
        assert_eq!(
            book.row(&row)["values"][book.column("Note")],
            json!({ "Text": "first" })
        );
    });
}

#[test]
fn binding_to_another_book_moves_the_leaf_and_says_what_stays_behind() {
    on_both_backends(|api| {
        let first = TestBook::new(
            api,
            "First",
            &[
                ("Status", json!({ "Selection": ["Draft"] })),
                ("Mood", json!("Text")),
                ("Done", json!("Checkbox")),
            ],
        );
        let second = TestBook::new(
            api,
            "Second",
            &[("status", json!({ "Selection": ["Other"] }))],
        );
        let id = leaf(api, "Alpha");
        let stays = leaf(api, "Stays");
        first.bind(
            &id,
            json!({
                first.column("Status"): { "Selection": "Draft" },
                first.column("Mood"): { "Text": "calm" },
                first.column("Done"): { "Checkbox": false },
            }),
        );
        first.bind(&stays, json!({}));

        let preview = api
            .preview_leaf_binding(second.id.clone(), id.clone())
            .expect("preview");
        assert!(!preview.already_bound);
        let carried: Value = serde_json::from_str(&preview.values_json).expect("values");
        assert_eq!(
            carried[second.column("status")],
            json!({ "Selection": "Draft" })
        );
        let behind: Vec<(String, String)> = preview
            .left_behind
            .into_iter()
            .map(|cell| (cell.column, cell.value_json))
            .collect();
        assert_eq!(behind, [("Mood".into(), r#"{"Text":"calm"}"#.into())]);
        assert_eq!(first.names(), ["Alpha", "Stays"], "a preview moves nothing");

        let row = second.bind(&id, json!({}));
        assert_eq!(first.names(), ["Stays"]);
        assert_eq!(second.names(), ["Alpha"]);
        assert_eq!(homes(api, &id), std::slice::from_ref(&second.id));
        assert_eq!(
            second.row(&row)["values"][second.column("status")],
            json!({ "Selection": "Draft" })
        );
        let book = api.get_book_json(second.id.clone()).expect("book");
        assert!(book.contains(r#""Draft""#));
        let schema: Value = serde_json::from_str(&book).expect("json");
        let offered = schema["properties"]
            .as_array()
            .expect("columns")
            .iter()
            .find(|p| p["name"] == "status")
            .expect("status")["type_"]["Selection"]
            .clone();
        assert_eq!(offered, json!(["Other", "Draft"]), "its option is offered");

        // The page turn follows: only the new book holds the leaf.
        let context = api
            .leaf_book_context(id.clone())
            .expect("context")
            .expect("bound");
        assert_eq!(context.book_id, second.id);

        // Discarding the old book and its pages spares the leaf that left.
        api.delete_book_cascade(first.id.clone()).expect("discard");
        assert_eq!(title(api, &id), "Alpha");
        assert!(
            api.list_leaves()
                .expect("leaves")
                .iter()
                .any(|l| l.id == id)
        );
        assert!(
            !api.list_leaves()
                .expect("leaves")
                .iter()
                .any(|l| l.id == stays)
        );
    });
}

#[test]
fn a_leaf_that_comes_back_finds_its_row_and_its_cells() {
    on_both_backends(|api| {
        let first = TestBook::new(api, "First", &[("Mood", json!("Text"))]);
        let second = TestBook::new(api, "Second", &[]);
        let id = leaf(api, "Alpha");
        first.bind(&id, json!({ first.column("Mood"): { "Text": "calm" } }));
        second.bind(&id, json!({}));
        api.update_leaf_title(id.clone(), "Renamed away".into())
            .expect("rename");

        let row = first.bind(&id, json!({}));
        assert_eq!(first.names(), ["Renamed away"]);
        assert!(second.rows().is_empty());
        let mood = first.row(&row)["values"][first.column("Mood")].clone();
        assert_eq!(mood, json!({ "Text": "calm" }));
    });
}

#[test]
fn an_explicit_empty_cell_wins_over_the_carried_one() {
    on_both_backends(|api| {
        let first = TestBook::new(api, "First", &[("Mood", json!("Text"))]);
        let second = TestBook::new(api, "Second", &[("Mood", json!("Text"))]);
        let id = leaf(api, "Alpha");
        first.bind(&id, json!({ first.column("Mood"): { "Text": "calm" } }));
        let row = second.bind(&id, json!({ second.column("Mood"): "Empty" }));
        let mood = second.row(&row)["values"][second.column("Mood")].clone();
        assert!(mood.is_null() || mood == json!("Empty"), "{mood}");
    });
}

#[test]
fn an_unknown_leaf_or_book_binds_nothing() {
    on_both_backends(|api| {
        let book = TestBook::new(api, "Book", &[]);
        let id = leaf(api, "Alpha");
        let nobody = Uuid::new_v4().to_string();
        assert!(
            api.attach_leaf_to_book(book.id.clone(), nobody.clone(), "{}".into())
                .is_err()
        );
        assert!(
            api.attach_leaf_to_book(nobody.clone(), id.clone(), "{}".into())
                .is_err()
        );
        assert!(api.preview_leaf_binding(nobody, id.clone()).is_err());
        assert!(book.rows().is_empty() && homes(api, &id).is_empty());
    });
}
