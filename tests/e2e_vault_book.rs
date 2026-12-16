//! End to end on the sample vault (`utilities/docs/vault-samples/`): read
//! the two books and their rows, rename a column the way § 9.7 says —
//! `.base` first with `renamed_from`, then every row, then clear the
//! marker — and check that every value survived and that nothing is left
//! to write.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use chrono::FixedOffset;
use pinkha::domain::book::{Book, PropertyValue};
use pinkha::domain::leaf::InlineText;
use pinkha::infrastructure::vault::book_format::obsidian::normalise;
use pinkha::infrastructure::vault::book_format::yaml::{emit, load};
use pinkha::infrastructure::vault::book_format::{
    BaseContext, FrontmatterLookup, RelationLinks, RowKeyEdit, apply_row_edits, parse_base,
    plan_column_rename, read_row, resume_rename_edits, row_frontmatter, should_write, write_base,
};
use uuid::Uuid;
use yaml_rust2::yaml::Hash;
use yaml_rust2::{Yaml, YamlLoader};

fn samples() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("utilities/docs/vault-samples")
}

struct Row {
    name: String,
    frontmatter: Hash,
}

/// The `.md` files directly in a book's folder, with their frontmatter.
fn rows(folder: &str) -> Vec<Row> {
    let mut rows: Vec<Row> = fs::read_dir(samples().join(folder))
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .map(|path| {
            let text = fs::read_to_string(&path).unwrap();
            let body = text.strip_prefix("---\n").unwrap();
            let end = body.find("\n---").unwrap();
            let doc = YamlLoader::load_from_str(&body[..end]).unwrap().remove(0);
            Row {
                name: path.file_stem().unwrap().to_string_lossy().into_owned(),
                frontmatter: doc.into_hash().unwrap(),
            }
        })
        .collect();
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    rows
}

fn row_id(row: &Row) -> Uuid {
    Uuid::parse_str(row.frontmatter.value("id").and_then(Yaml::as_str).unwrap()).unwrap()
}

/// The index, reduced to file names: `[[Frank Herbert]]` ↔ its id.
struct Index(Vec<(Uuid, String)>);

impl RelationLinks for Index {
    fn link_target(&self, leaf_id: Uuid) -> Option<String> {
        self.0
            .iter()
            .find(|(id, _)| *id == leaf_id)
            .map(|(_, n)| n.clone())
    }

    fn resolve_link(&self, target: &str) -> Option<Uuid> {
        self.0.iter().find(|(_, n)| n == target).map(|(id, _)| *id)
    }
}

fn title(name: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: name.to_string(),
        styles: vec![],
    }]
}

fn read_values(
    book: &Book,
    rows: &[Row],
    index: &Index,
) -> HashMap<String, HashMap<String, PropertyValue>> {
    let paris = FixedOffset::east_opt(3600).unwrap();
    rows.iter()
        .map(|row| {
            let read = read_row(book, &row.frontmatter, &title(&row.name), index, &paris);
            assert!(read.unresolved_links.is_empty(), "{}", row.name);
            assert!(read.unreadable.is_empty(), "{}", row.name);
            let by_name = book
                .properties
                .iter()
                .filter_map(|p| Some((p.name.clone(), read.values.get(&p.id)?.clone())))
                .collect();
            (row.name.clone(), by_name)
        })
        .collect()
}

#[test]
fn a_book_read_renamed_and_written_keeps_every_value() {
    // Read the target book first: Lectures' relation and rollup point at it.
    let auteurs_text = fs::read_to_string(samples().join("Auteurs/Auteurs.base")).unwrap();
    let auteurs = parse_base(&auteurs_text, &BaseContext::new("Auteurs"))
        .unwrap()
        .book;
    let index = Index(
        rows("Auteurs")
            .iter()
            .map(|r| (row_id(r), r.name.clone()))
            .collect(),
    );
    assert_eq!(index.0.len(), 2);

    let books = vec![auteurs];
    let ctx = BaseContext::new("Lectures").with_foreign(&books);
    let base_text = fs::read_to_string(samples().join("Lectures/Lectures.base")).unwrap();
    let parsed = parse_base(&base_text, &ctx).unwrap();
    let lectures = rows("Lectures");
    assert_eq!(
        lectures.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        ["Dune", "La Main gauche de la nuit", "Les Dépossédés"]
    );
    let before = read_values(&parsed.book, &lectures, &index);
    assert_eq!(
        before["Dune"]["Auteur"],
        PropertyValue::Relation(vec![index.resolve_link("Frank Herbert").unwrap()])
    );
    assert_eq!(
        before["Dune"]["Statut"],
        PropertyValue::Selection(Some("Lu".into()))
    );
    assert_eq!(
        before["Dune"]["Lu le"],
        PropertyValue::Date("2026-02-20".into())
    );
    assert_eq!(
        before["Les Dépossédés"]["Prêté"],
        PropertyValue::Checkbox(true)
    );

    // Writing the rows back gives the frontmatter the sample holds.
    let dune = &lectures[0];
    let paris = FixedOffset::east_opt(3600).unwrap();
    let dune_values = read_row(
        &parsed.book,
        &dune.frontmatter,
        &title("Dune"),
        &index,
        &paris,
    )
    .values;
    let rewritten: Vec<String> = row_frontmatter(&parsed.book, &dune_values, &index)
        .iter()
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(
        rewritten,
        ["Auteur", "Statut", "Genres", "Pages", "Lu le", "Prêté"]
    );

    // 1. Plan the rename; the .base is written first, carrying renamed_from.
    let statut = parsed
        .book
        .properties
        .iter()
        .find(|p| p.name == "Statut")
        .unwrap()
        .id;
    let row_refs: Vec<(Uuid, &dyn FrontmatterLookup)> = lectures
        .iter()
        .map(|r| (row_id(r), &r.frontmatter as &dyn FrontmatterLookup))
        .collect();
    let plan = plan_column_rename(
        &parsed.book,
        Some(&parsed.extras),
        statut,
        "État",
        &row_refs,
    )
    .unwrap();
    assert_eq!(plan.rows.len(), 3, "every row has a Statut");
    for (_, edits) in &plan.rows {
        assert_eq!(
            edits,
            &vec![RowKeyEdit::Rename {
                from: "Statut".into(),
                to: "État".into()
            }]
        );
    }
    let base_during = write_base(&plan.book, &ctx, Some(&plan.extras));
    assert!(base_during.contains("      renamed_from: Statut\n"));

    // 2. An interruption after the first row: reindexing finds the rest.
    let during = parse_base(&base_during, &ctx).unwrap();
    let mut renamed: Vec<Row> = Vec::new();
    for (i, row) in lectures.iter().enumerate() {
        let edits = if i == 0 {
            plan.rows
                .iter()
                .find(|(id, _)| *id == row_id(row))
                .unwrap()
                .1
                .clone()
        } else {
            resume_rename_edits(&during.book, &during.extras, &row.frontmatter)
        };
        renamed.push(Row {
            name: row.name.clone(),
            frontmatter: apply_row_edits(&row.frontmatter, &edits),
        });
    }
    for (row, original) in renamed.iter().zip(&lectures) {
        assert!(resume_rename_edits(&during.book, &during.extras, &row.frontmatter).is_empty());
        // The key moved in place: the row keeps its key order.
        let position = |fm: &Hash, key: &str| fm.keys().position(|k| k.as_str() == Some(key));
        assert_eq!(
            position(&row.frontmatter, "État"),
            position(&original.frontmatter, "Statut")
        );
        assert_eq!(position(&row.frontmatter, "Statut"), None);
    }

    // 3. No row carries the old name: clear the marker, write again.
    let mut extras = during.extras.clone();
    extras.clear_renamed_from(statut);
    let base_after = write_base(&during.book, &ctx, Some(&extras));
    assert!(!base_after.contains("renamed_from"));
    assert!(!base_after.contains("Statut"));

    // Every value survived, under the new name.
    let final_book = parse_base(&base_after, &ctx).unwrap();
    let after = read_values(&final_book.book, &renamed, &index);
    for (row, values) in &before {
        for (column, value) in values {
            let column = if column == "Statut" {
                "État"
            } else {
                column.as_str()
            };
            assert_eq!(&after[row][column], value, "{row} / {column}");
        }
    }

    // Nothing left to write, and Obsidian has nothing to change.
    assert_eq!(
        should_write(Some(&base_after), &final_book.book, &ctx),
        Ok(None)
    );
    assert_eq!(emit(&normalise(&load(&base_after).unwrap())), base_after);
}
