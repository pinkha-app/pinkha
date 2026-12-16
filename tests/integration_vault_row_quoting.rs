//! A book row's column values are quoted the way Obsidian quotes them
//! (VAULT-FORMAT § 4.3, § 18.1, § 19.2): Obsidian rewrites the whole
//! frontmatter with `stringifyYaml` whenever a property is edited in its
//! interface, so any other quoting would come back as noise on every key.
//!
//! - the oracle: `tests/fixtures/vault_book/obsidian/row-values.json`, what
//!   the `yaml` package Obsidian bundles writes for ~1,500 values (generator
//!   and provenance in `row-values.mjs`, next to it);
//! - the sample vault's rows, in the new form and in the older
//!   always-double-quoted one;
//! - properties: arbitrary values round-trip, and the output is the emitter's.

mod vault_support;

use std::collections::HashMap;
use std::path::Path;

use pinkha::domain::book::{Book, PropertyValue};
use pinkha::infrastructure::vault::book_format::yaml::{self, Node};
use pinkha::infrastructure::vault::book_format::{
    BaseContext, FrontmatterValue, RelationLinks, frontmatter_entry, parse_base, read_row,
    row_frontmatter, row_keys, values_equivalent,
};
use pinkha::infrastructure::vault::leaf_format::{
    ParsedLeaf, RowFrontmatter, WriteContext, write_leaf,
};
use proptest::prelude::*;
use serde_json::Value;
use uuid::Uuid;
use vault_support::SampleVault;
use vault_support::zones::PARIS;
use yaml_rust2::{Yaml, YamlLoader};

// ---------------------------------------------------------------------------
// The oracle
// ---------------------------------------------------------------------------

struct OracleCase {
    key: String,
    value: Value,
    yaml: String,
}

fn oracle() -> Vec<OracleCase> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/vault_book/obsidian/row-values.json");
    let text = std::fs::read_to_string(path).expect("oracle fixture");
    let root: Value = serde_json::from_str(&text).expect("oracle JSON");
    root["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|case| OracleCase {
            key: case["key"].as_str().expect("key").to_string(),
            value: case["value"].clone(),
            yaml: case["yaml"].as_str().expect("yaml").to_string(),
        })
        .collect()
}

/// The values Pinkha could write for a JavaScript value: a string is a Text
/// or a Date to Pinkha, and the same string to Obsidian.
fn pinkha_values(value: &Value) -> Vec<FrontmatterValue> {
    match value {
        Value::String(s) => vec![
            FrontmatterValue::Text(s.clone()),
            FrontmatterValue::Date(s.clone()),
        ],
        Value::Number(n) => vec![FrontmatterValue::Number(n.as_f64().expect("a float"))],
        Value::Bool(b) => vec![FrontmatterValue::Checkbox(*b)],
        Value::Array(items) => vec![FrontmatterValue::List(
            items
                .iter()
                .map(|item| FrontmatterValue::Text(item.as_str().expect("a string").into()))
                .collect(),
        )],
        other => panic!("no Pinkha value for {other}"),
    }
}

#[test]
fn every_value_is_written_exactly_as_obsidian_writes_it() {
    let cases = oracle();
    assert!(cases.len() > 1_000, "the whole oracle is read");
    let mut mismatches = Vec::new();
    for case in &cases {
        for value in pinkha_values(&case.value) {
            let written = format!("{}\n", frontmatter_entry(&case.key, &value));
            if written != case.yaml {
                mismatches.push(format!(
                    "{:?} = {:?}\n  Obsidian: {:?}\n  Pinkha:   {:?}",
                    case.key, value, case.yaml, written
                ));
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} of {} values differ from Obsidian:\n{}",
        mismatches.len(),
        cases.len(),
        mismatches.join("\n")
    );
}

/// Text in the domain of § 1.1: no control character but `\n` and `\t`.
fn in_domain(s: &str) -> bool {
    !s.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
}

#[test]
fn every_oracle_string_reads_back_as_itself() {
    for case in oracle() {
        let Value::String(s) = &case.value else {
            continue;
        };
        if !in_domain(s) {
            continue;
        }
        let docs = YamlLoader::load_from_str(&case.yaml).expect("Obsidian's YAML loads");
        let read = docs[0][case.key.as_str()].clone();
        assert_eq!(read, Yaml::String(s.clone()), "{:?}", case.yaml);
    }
}

// ---------------------------------------------------------------------------
// The sample vault
// ---------------------------------------------------------------------------

/// Relation targets by file name, as the vault index would resolve them.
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

struct Books {
    vault: SampleVault,
    index: Index,
    /// The row files of each book, with the book they belong to.
    rows: Vec<(String, Book)>,
}

fn books() -> Books {
    let vault = SampleVault::load();
    let base = |path: &str| {
        std::fs::read_to_string(vault_support::root().join(path)).expect("a sample .base")
    };
    let auteurs = parse_base(&base("Auteurs/Auteurs.base"), &BaseContext::new("Auteurs"))
        .expect("Auteurs.base")
        .book;
    let foreign = vec![auteurs.clone()];
    let lectures = parse_base(
        &base("Lectures/Lectures.base"),
        &BaseContext::new("Lectures").with_foreign(&foreign),
    )
    .expect("Lectures.base")
    .book;
    let in_folder = |folder: &str| -> Vec<String> {
        vault
            .files
            .iter()
            .map(|f| f.path.clone())
            .filter(|p| {
                p.strip_prefix(&format!("{folder}/"))
                    .is_some_and(|rest| !rest.contains('/'))
            })
            .collect()
    };
    let index = Index(
        in_folder("Auteurs")
            .iter()
            .map(|p| (vault.file(p).id, vault.file(p).stem.clone()))
            .collect(),
    );
    let mut rows: Vec<(String, Book)> = in_folder("Auteurs")
        .into_iter()
        .map(|p| (p, auteurs.clone()))
        .collect();
    rows.extend(
        in_folder("Lectures")
            .into_iter()
            .map(|p| (p, lectures.clone())),
    );
    assert_eq!(rows.len(), 5, "two authors, three readings");
    Books { vault, index, rows }
}

fn row_values(books: &Books, book: &Book, parsed: &ParsedLeaf) -> HashMap<Uuid, PropertyValue> {
    let read = read_row(
        book,
        &parsed.frontmatter,
        &parsed.leaf.title,
        &books.index,
        &PARIS,
    );
    assert!(read.unreadable.is_empty());
    assert!(read.unresolved_links.is_empty());
    read.values
}

fn write_with_row(
    books: &Books,
    path: &str,
    parsed: &ParsedLeaf,
    keys: &[String],
    entries: &[(String, FrontmatterValue)],
) -> String {
    let file = books.vault.file(path);
    let table = books.vault.table_for(path);
    let ctx = WriteContext {
        file_stem: &file.stem,
        zone: &PARIS,
        links: &table,
        block_refs: &parsed.block_refs,
        previous: Some(&parsed.source),
        deleted_at: None,
        row: Some(RowFrontmatter { keys, entries }),
    };
    write_leaf(&parsed.leaf, &ctx)
}

/// The sample rows in the older style: every string value in double quotes.
fn old_style(text: &str, entries: &[(String, FrontmatterValue)]) -> String {
    let mut out = text.to_string();
    for (key, value) in entries {
        let line = format!("{}\n", frontmatter_entry(key, value));
        out = out.replacen(&line, &old_entry(key, value), 1);
    }
    out
}

/// One entry as the row codec wrote it before: strings in double quotes.
fn old_entry(key: &str, value: &FrontmatterValue) -> String {
    match value {
        FrontmatterValue::Text(s) => format!("{key}: \"{s}\"\n"),
        FrontmatterValue::List(items) => {
            let items: Vec<String> = items
                .iter()
                .map(|item| match item {
                    FrontmatterValue::Text(s) => format!("  - \"{s}\"\n"),
                    other => panic!("no list of {other:?} in the samples"),
                })
                .collect();
            format!("{key}:\n{}", items.concat())
        }
        other => format!("{}\n", frontmatter_entry(key, other)),
    }
}

#[test]
fn the_sample_rows_are_exactly_what_pinkha_writes() {
    let books = books();
    for (path, book) in &books.rows {
        let parsed = books.vault.parse(path, &PARIS);
        let values = row_values(&books, book, &parsed);
        let entries = row_frontmatter(book, &values, &books.index);
        assert!(!entries.is_empty(), "{path} has values");
        let text = &books.vault.file(path).text;
        for (key, value) in &entries {
            let line = format!("\n{}\n", frontmatter_entry(key, value));
            assert!(text.contains(&line), "{path}: {line:?} is not in\n{text}");
        }
        // Nothing to rewrite: the file is given back.
        let keys = row_keys(book);
        assert_eq!(
            &write_with_row(&books, path, &parsed, &keys, &entries),
            text
        );
    }
}

#[test]
fn rows_in_the_old_double_quoted_style_keep_their_values_and_their_bytes() {
    let mut books = books();
    let rows = books.rows.clone();
    for (path, book) in &rows {
        let parsed = books.vault.parse(path, &PARIS);
        let values = row_values(&books, book, &parsed);
        let entries = row_frontmatter(book, &values, &books.index);
        let keys = row_keys(book);
        let new_text = books.vault.file(path).text.clone();
        let old_text = old_style(&new_text, &entries);
        assert_ne!(old_text, new_text, "{path} has a string to quote");

        let index = books
            .vault
            .files
            .iter()
            .position(|f| &f.path == path)
            .expect("the sample");
        books.vault.files[index].text = old_text.clone();
        let old_parsed = books.vault.parse(path, &PARIS);

        // Same values, whichever style.
        assert_eq!(row_values(&books, book, &old_parsed), values, "{path}");
        // Untouched: given back byte for byte, old quotes included.
        assert_eq!(
            write_with_row(&books, path, &old_parsed, &keys, &entries),
            old_text,
            "{path}"
        );
        // A leaf edit leaves every row key as it was, old quotes included.
        let mut locked = old_parsed.clone();
        locked.leaf.locked = true;
        let written = write_with_row(&books, path, &locked, &keys, &entries);
        for (key, value) in &entries {
            let entry = old_entry(key, value);
            assert!(written.contains(&entry), "{path}: {entry:?} was rewritten");
        }
        assert!(written.contains("pinkha_locked: true\n"));
        // A changed value is written again, in the new form, alone.
        let mut changed = entries.clone();
        let (key, _) = changed
            .iter()
            .find(|(_, v)| matches!(v, FrontmatterValue::Text(_)))
            .cloned()
            .expect("a text value");
        for (k, v) in changed.iter_mut() {
            if *k == key {
                *v = FrontmatterValue::Text("12".into());
            }
        }
        let written = write_with_row(&books, path, &old_parsed, &keys, &changed);
        assert!(written.contains(&format!("\n{key}: \"12\"\n")), "{written}");
        for (k, value) in entries.iter().filter(|(k, _)| *k != key) {
            let entry = old_entry(k, value);
            assert!(written.contains(&entry), "{path}: {entry:?} was rewritten");
        }

        books.vault.files[index].text = new_text;
    }
}

// ---------------------------------------------------------------------------
// Properties
// ---------------------------------------------------------------------------

fn any_string() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-zA-Z0-9 éÀ📚'\"#:\\-\\[\\]{}*!|>%@`,?.~\\\\=<+\\t\\n]{0,16}",
        "\\PC{0,12}",
        prop::sample::select(vec![
            "true",
            "False",
            "null",
            "~",
            "12",
            "-1.5",
            ".inf",
            "0x1F",
            "#x",
            "a: b",
            "- x",
            "2026-01-01",
            "yes",
            "---",
            "...",
            " a\nb",
            "a\n\nb\n\n",
            "a\n ",
        ])
        .prop_map(String::from),
    ]
}

fn any_value() -> impl Strategy<Value = FrontmatterValue> {
    let leaf = prop_oneof![
        any_string().prop_map(FrontmatterValue::Text),
        any_string().prop_map(FrontmatterValue::Date),
        any::<f64>()
            .prop_filter("finite", |f| f.is_finite())
            .prop_map(FrontmatterValue::Number),
        any::<bool>().prop_map(FrontmatterValue::Checkbox),
    ];
    prop_oneof![
        4 => leaf,
        1 => prop::collection::vec(any_string().prop_map(FrontmatterValue::Text), 0..4)
            .prop_map(FrontmatterValue::List),
    ]
}

fn any_key() -> impl Strategy<Value = String> {
    prop_oneof![
        "[A-Za-zé][A-Za-z0-9 é_.'\\-]{0,10}",
        prop::sample::select(vec!["12", "a: b", "#k", "true", "Lu le", "-x"])
            .prop_map(String::from),
    ]
}

/// Whether a value read back is the value written: strings exactly, numbers
/// by value (`412` reads as an integer).
fn same(read: &Yaml, written: &FrontmatterValue) -> bool {
    match (read, written) {
        (Yaml::String(r), FrontmatterValue::Text(w) | FrontmatterValue::Date(w)) => r == w,
        (Yaml::Integer(i), FrontmatterValue::Number(n)) => *i as f64 == *n,
        (Yaml::Real(_), FrontmatterValue::Number(n)) => read.as_f64() == Some(*n),
        (Yaml::Boolean(r), FrontmatterValue::Checkbox(w)) => r == w,
        (Yaml::Array(r), FrontmatterValue::List(w)) => {
            r.len() == w.len() && r.iter().zip(w).all(|(r, w)| same(r, w))
        }
        _ => false,
    }
}

proptest! {
    #![proptest_config(vault_support::proptest_ci::config(1024))]

    /// Any value reads back as itself, under any key.
    #[test]
    fn arbitrary_values_round_trip(key in any_key(), value in any_value()) {
        let entry = frontmatter_entry(&key, &value);
        let docs = YamlLoader::load_from_str(&format!("{entry}\n"));
        prop_assert!(docs.is_ok(), "{entry}");
        let docs = docs.unwrap_or_default();
        let read = docs.first().map(|d| d[key.as_str()].clone()).unwrap_or(Yaml::BadValue);
        prop_assert!(same(&read, &value), "{value:?} → {entry:?} → {read:?}");
    }

    /// A row value is written by the emitter that writes every other key of
    /// the frontmatter, and a string is plain exactly when Obsidian's rule
    /// allows it.
    #[test]
    fn values_follow_the_obsidian_rules(key in any_key(), text in any_string()) {
        let value = FrontmatterValue::Text(text.clone());
        let entry = frontmatter_entry(&key, &value);
        let emitted = yaml::emit(&Node::Map(vec![(key.clone(), Node::Str(text.clone()))]));
        prop_assert_eq!(format!("{entry}\n"), emitted);

        let written_key = yaml::emit(&Node::Map(vec![(key.clone(), Node::Null)]));
        let written_key = written_key.trim_end_matches('\n').trim_end_matches(':');
        let plain = entry == format!("{written_key}: {text}");
        prop_assert_eq!(plain, obsidian_writes_plain(&text), "{:?} → {:?}", text, entry);
    }

    /// Whole rows still round-trip, through the row codec.
    #[test]
    fn row_values_are_equivalent_after_a_round_trip(texts in prop::collection::vec(any_string(), 1..4)) {
        let book = Book::new(
            vec![],
            texts
                .iter()
                .enumerate()
                .map(|(i, _)| pinkha::domain::book::Property::new(
                    format!("C{i}"),
                    pinkha::domain::book::PropertyType::Text,
                ))
                .collect(),
        );
        let values: HashMap<Uuid, PropertyValue> = book
            .properties
            .iter()
            .zip(&texts)
            .map(|(p, t)| (p.id, PropertyValue::Text(t.clone())))
            .collect();
        let lines: Vec<String> = row_frontmatter(&book, &values, &Index(vec![]))
            .iter()
            .map(|(k, v)| frontmatter_entry(k, v))
            .collect();
        let text = format!("{}\n", lines.join("\n"));
        let docs = YamlLoader::load_from_str(&text);
        prop_assert!(docs.is_ok(), "{text}");
        let docs = docs.unwrap_or_default();
        let fm = docs.first().cloned().unwrap_or(Yaml::Null);
        let fm = if fm.is_null() { Yaml::Hash(Default::default()) } else { fm };
        let read = read_row(&book, &fm, &[], &Index(vec![]), &PARIS);
        for p in &book.properties {
            let written = values.get(&p.id).cloned().unwrap_or(PropertyValue::Empty);
            let back = read.values.get(&p.id).cloned().unwrap_or(PropertyValue::Empty);
            prop_assert!(values_equivalent(&written, &back), "{written:?} → {back:?}\n{text}");
        }
    }
}

/// Obsidian's rule for a plain string value, restated from the `yaml`
/// package (`stringifyString` → `plainString`) on one line of text: no
/// control character, nothing plain style would cut or change, and nothing
/// the YAML 1.2 core schema would read as another type.
fn obsidian_writes_plain(s: &str) -> bool {
    if s.is_empty() || s.contains('\n') {
        return false;
    }
    let control = |c: char| {
        let c = c as u32;
        c <= 0x08 || (0x0b..=0x1f).contains(&c) || (0x7f..=0x9f).contains(&c)
    };
    if s.chars().any(control) {
        return false;
    }
    let first = s.chars().next().unwrap_or(' ');
    if "\t ,[]{}#&*!|>'\"%@`".contains(first) {
        return false;
    }
    if s == "-"
        || s == "?"
        || s.starts_with("- ")
        || s.starts_with("? ")
        || s.starts_with("-\t")
        || s.starts_with("?\t")
    {
        return false;
    }
    if s.contains(": ") || s.contains(":\t") || s.contains(" #") || s.contains("\t#") {
        return false;
    }
    if s.ends_with([' ', '\t', ':']) {
        return false;
    }
    !reads_as_another_type(s)
}

/// The YAML 1.2 core schema's non-string scalars (the `yaml` package's
/// `core` tags: null, booleans, integers in base 8, 10 and 16, floats,
/// infinities, NaN), or anything `yaml-rust2` would not read as a string.
fn reads_as_another_type(s: &str) -> bool {
    fn all(t: &str, ok: fn(char) -> bool) -> bool {
        !t.is_empty() && t.chars().all(ok)
    }
    let decimal = |c: char| c.is_ascii_digit();
    let signed = s.strip_prefix(['-', '+']).unwrap_or(s);
    // `[-+]?(\.[0-9]+|[0-9]+\.[0-9]*)` and `[-+]?(\.[0-9]+|[0-9]+(\.[0-9]*)?)[eE][-+]?[0-9]+`.
    let float = || {
        let (mantissa, exponent) = match signed.split_once(['e', 'E']) {
            Some((m, e)) => (m, Some(e)),
            None => (signed, None),
        };
        let dotted = match mantissa.split_once('.') {
            Some(("", fraction)) => all(fraction, decimal),
            Some((integer, fraction)) => all(integer, decimal) && fraction.chars().all(decimal),
            None => false,
        };
        match exponent {
            None => dotted,
            Some(e) => {
                (dotted || all(mantissa, decimal))
                    && all(e.strip_prefix(['-', '+']).unwrap_or(e), decimal)
            }
        }
    };
    matches!(
        s,
        "~" | "null" | "Null" | "NULL" | "true" | "True" | "TRUE" | "false" | "False" | "FALSE"
    ) || s
        .strip_prefix("0o")
        .is_some_and(|t| all(t, |c| ('0'..='7').contains(&c)))
        || s.strip_prefix("0x")
            .is_some_and(|t| all(t, |c| c.is_ascii_hexdigit()))
        || all(signed, decimal)
        || float()
        || matches!(signed, ".inf" | ".Inf" | ".INF")
        || matches!(s, ".nan" | ".NaN" | ".NAN")
        || !matches!(Yaml::from_str(s), Yaml::String(_))
}
