//! A book row's column values in its leaf's frontmatter, keyed by column
//! **name** (VAULT-FORMAT § 9.3).
//!
//! The leaf codec owns the frontmatter of a leaf; this module only says
//! which keys belong to the book and what they hold. The contract between
//! the two:
//!
//! - writing: [`row_frontmatter`] gives the book's keys and values, in
//!   column order; [`is_row_key`] tells which existing keys to replace;
//! - reading: the leaf codec hands its parsed frontmatter through
//!   [`FrontmatterLookup`], and [`read_row`] returns the values by column id;
//! - [`frontmatter_entry`] writes one key in Obsidian's normalised form
//!   (§ 4.3, § 18.1) through the vault's one YAML emitter, like every other
//!   key of the frontmatter.
//!
//! Reading accepts any YAML: a row written in the older always-double-quoted
//! style reads to the same values.

use std::collections::HashMap;

use uuid::Uuid;
use yaml_rust2::Yaml;
use yaml_rust2::yaml::Hash;

use super::dates::{self, DateParts, WallClockZone};
use super::yaml::{self, Node};
use crate::domain::book::{Book, Property, PropertyType, PropertyValue};
use crate::domain::leaf::InlineText;

/// Prefix of the key that holds the instant of a Date column with a time
/// (`Lu le` → `pinkha_instant_Lu le`), the column counterpart of
/// `created` / `pinkha_created` (§ 16). A column name never starts with
/// `pinkha_` (§ 9.6), so this key can never be a column.
pub const INSTANT_KEY_PREFIX: &str = "pinkha_instant_";

/// The key holding the instant of the Date column `column`.
pub fn instant_key(column: &str) -> String {
    format!("{INSTANT_KEY_PREFIX}{column}")
}

/// A frontmatter value, typed the way the file writes it. Every variant is
/// written the way Obsidian's `stringifyYaml` writes the JavaScript value it
/// holds for the property (§ 4.3): a string plain unless plain would read
/// back as something else, a number as `String(number)`.
#[derive(Debug, Clone, PartialEq)]
pub enum FrontmatterValue {
    Text(String),
    /// A date or date-time: a string to YAML, as to Obsidian. It never needs
    /// quotes, so it stays bare and Obsidian recognises it.
    Date(String),
    Number(f64),
    Checkbox(bool),
    List(Vec<FrontmatterValue>),
}

impl FrontmatterValue {
    /// The value in the vault's YAML tree, as Obsidian holds it in memory.
    pub fn to_node(&self) -> Node {
        match self {
            Self::Text(s) | Self::Date(s) => Node::Str(s.clone()),
            Self::Number(n) => Node::Float(*n),
            Self::Checkbox(b) => Node::Bool(*b),
            Self::List(items) => Node::Seq(items.iter().map(Self::to_node).collect()),
        }
    }

    pub fn to_yaml(&self) -> Yaml {
        yaml::to_yaml(&self.to_node())
    }
}

/// One frontmatter entry, without a trailing newline: the lines Obsidian
/// writes for this property when it rewrites the frontmatter.
pub fn frontmatter_entry(key: &str, value: &FrontmatterValue) -> String {
    let document = yaml::emit(&Node::Map(vec![(key.to_string(), value.to_node())]));
    match document.strip_suffix('\n') {
        Some(entry) => entry.to_string(),
        None => document,
    }
}

/// Read access to a parsed frontmatter.
pub trait FrontmatterLookup {
    fn value(&self, key: &str) -> Option<&Yaml>;
}

impl FrontmatterLookup for Hash {
    fn value(&self, key: &str) -> Option<&Yaml> {
        self.get(&Yaml::String(key.to_string()))
    }
}

impl FrontmatterLookup for Yaml {
    fn value(&self, key: &str) -> Option<&Yaml> {
        self.as_hash().and_then(|h| h.value(key))
    }
}

/// Wikilinks for Relation columns. The vault index implements it.
pub trait RelationLinks {
    /// The link target of a leaf, as written inside `[[…]]`: the shortest
    /// unique path (`Frank Herbert`, or `Auteurs/Frank Herbert`).
    fn link_target(&self, leaf_id: Uuid) -> Option<String>;
    /// The leaf a link target designates.
    fn resolve_link(&self, target: &str) -> Option<Uuid>;
}

/// No index: every relation is written by id, and only ids read back.
pub struct NoRelationLinks;

impl RelationLinks for NoRelationLinks {
    fn link_target(&self, _leaf_id: Uuid) -> Option<String> {
        None
    }

    fn resolve_link(&self, _target: &str) -> Option<Uuid> {
        None
    }
}

/// True when a column keeps a value in the frontmatter.
fn has_frontmatter_value(property: &Property) -> bool {
    !matches!(
        property.type_,
        PropertyType::Title | PropertyType::Rollup { .. }
    )
}

/// The frontmatter keys the book owns: every column with a value, plus the
/// instant key of each Date column.
pub fn row_keys(book: &Book) -> Vec<String> {
    let mut keys = Vec::new();
    for property in book.properties.iter().filter(|p| has_frontmatter_value(p)) {
        keys.push(property.name.clone());
        if property.type_ == PropertyType::Date {
            keys.push(instant_key(&property.name));
        }
    }
    keys
}

pub fn is_row_key(book: &Book, key: &str) -> bool {
    row_keys(book).iter().any(|k| k == key)
}

/// The book's keys for one row, in column order. Empty cells are left out
/// (N7); `Checkbox(false)` is written.
pub fn row_frontmatter(
    book: &Book,
    values: &HashMap<Uuid, PropertyValue>,
    links: &dyn RelationLinks,
) -> Vec<(String, FrontmatterValue)> {
    book.properties
        .iter()
        .filter(|p| has_frontmatter_value(p))
        .flat_map(|p| match values.get(&p.id) {
            Some(value) => write_value(&p.name, value, links),
            None => vec![],
        })
        .collect()
}

/// The keys one value takes: none when empty, two for a date with a time.
pub fn write_value(
    column: &str,
    value: &PropertyValue,
    links: &dyn RelationLinks,
) -> Vec<(String, FrontmatterValue)> {
    let text = |s: &str| FrontmatterValue::Text(s.to_string());
    let single = |v: FrontmatterValue| vec![(column.to_string(), v)];
    match value {
        PropertyValue::Empty | PropertyValue::Selection(None) => vec![],
        PropertyValue::Text(s) | PropertyValue::Url(s) | PropertyValue::Selection(Some(s)) => {
            if s.is_empty() {
                vec![]
            } else {
                single(text(s))
            }
        }
        PropertyValue::Title(runs) => {
            let plain: String = runs.iter().map(|r| r.content.as_str()).collect();
            if plain.is_empty() {
                vec![]
            } else {
                single(text(&plain))
            }
        }
        PropertyValue::Number(n) => single(FrontmatterValue::Number(*n)),
        PropertyValue::Checkbox(b) => single(FrontmatterValue::Checkbox(*b)),
        PropertyValue::SelectionMultiple(options) if options.is_empty() => vec![],
        PropertyValue::SelectionMultiple(options) => single(FrontmatterValue::List(
            options.iter().map(|o| text(o)).collect(),
        )),
        PropertyValue::Relation(ids) if ids.is_empty() => vec![],
        PropertyValue::Relation(ids) => single(FrontmatterValue::List(
            ids.iter()
                .map(|id| match links.link_target(*id) {
                    Some(target) => text(&format!("[[{target}]]")),
                    // No file to link to: the id keeps the relation (O10-B).
                    None => text(&id.to_string()),
                })
                .collect(),
        )),
        PropertyValue::Date(d) if d.is_empty() => vec![],
        PropertyValue::Date(d) => match dates::split(d) {
            DateParts::Date(date) => single(FrontmatterValue::Date(date)),
            DateParts::WallAndInstant { wall, instant } => vec![
                (column.to_string(), FrontmatterValue::Date(wall)),
                (instant_key(column), FrontmatterValue::Date(instant)),
            ],
            DateParts::Other(other) => single(text(&other)),
        },
    }
}

/// What reading a row found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RowRead {
    /// Values by column id; an empty cell has no entry (N7).
    pub values: HashMap<Uuid, PropertyValue>,
    /// The row's keys are not in the form Pinkha writes (§ 16: a date's
    /// wall clock edited in Obsidian, an instant missing). Advisory: reading
    /// never writes (§ 1.3); the next write of the row fixes it.
    pub needs_rewrite: bool,
    /// Relation links that resolve to no leaf, by column.
    pub unresolved_links: Vec<(Uuid, String)>,
    /// Selection values that are not among the column's options (the
    /// options list extends, § 9.3).
    pub unknown_options: Vec<(Uuid, String)>,
    /// Columns whose key holds a value of another type; the key must be
    /// kept as written.
    pub unreadable: Vec<Uuid>,
}

/// Reads the book's columns from a row's frontmatter. `title` is the leaf's
/// title (the file name, O7), which is the Title column's value.
pub fn read_row(
    book: &Book,
    frontmatter: &dyn FrontmatterLookup,
    title: &[InlineText],
    links: &dyn RelationLinks,
    zone: &dyn WallClockZone,
) -> RowRead {
    let mut read = RowRead::default();
    for property in &book.properties {
        if property.type_ == PropertyType::Title {
            if !title.is_empty() {
                read.values
                    .insert(property.id, PropertyValue::Title(title.to_vec()));
            }
            continue;
        }
        if let Some(value) = read_value(property, frontmatter, links, zone, &mut read) {
            read.values.insert(property.id, value);
        }
    }
    read
}

fn scalar_text(value: &Yaml) -> Option<String> {
    match value {
        Yaml::String(s) | Yaml::Real(s) => Some(s.clone()),
        Yaml::Integer(i) => Some(i.to_string()),
        Yaml::Boolean(b) => Some(b.to_string()),
        _ => None,
    }
}

/// The items of a list value; a lone scalar is a list of one.
fn list_items(value: &Yaml) -> Vec<&Yaml> {
    match value {
        Yaml::Array(items) => items.iter().collect(),
        Yaml::Null => vec![],
        other => vec![other],
    }
}

fn read_value(
    property: &Property,
    frontmatter: &dyn FrontmatterLookup,
    links: &dyn RelationLinks,
    zone: &dyn WallClockZone,
    read: &mut RowRead,
) -> Option<PropertyValue> {
    let id = property.id;
    if property.type_ == PropertyType::Date {
        return read_date(property, frontmatter, zone, read);
    }
    let raw = frontmatter.value(&property.name)?;
    if matches!(raw, Yaml::Null) {
        return None;
    }
    let mut unreadable = || {
        read.unreadable.push(id);
        None
    };
    match &property.type_ {
        PropertyType::Title | PropertyType::Rollup { .. } | PropertyType::Date => None,
        PropertyType::Text | PropertyType::Url => match scalar_text(raw) {
            Some(s) if s.is_empty() => None,
            Some(s) if property.type_ == PropertyType::Url => Some(PropertyValue::Url(s)),
            Some(s) => Some(PropertyValue::Text(s)),
            None => unreadable(),
        },
        PropertyType::Number => match raw {
            Yaml::Integer(i) => Some(PropertyValue::Number(*i as f64)),
            Yaml::Real(_) => raw.as_f64().map(PropertyValue::Number),
            Yaml::String(s) => match s.trim().parse::<f64>() {
                Ok(n) if n.is_finite() => Some(PropertyValue::Number(n)),
                _ => unreadable(),
            },
            _ => unreadable(),
        },
        PropertyType::Checkbox => match raw {
            Yaml::Boolean(b) => Some(PropertyValue::Checkbox(*b)),
            Yaml::String(s) if s.eq_ignore_ascii_case("true") => {
                Some(PropertyValue::Checkbox(true))
            }
            Yaml::String(s) if s.eq_ignore_ascii_case("false") => {
                Some(PropertyValue::Checkbox(false))
            }
            _ => unreadable(),
        },
        PropertyType::Selection(options) => match scalar_text(raw) {
            Some(s) if s.is_empty() => None,
            Some(s) => {
                if !options.contains(&s) {
                    read.unknown_options.push((id, s.clone()));
                }
                Some(PropertyValue::Selection(Some(s)))
            }
            None => unreadable(),
        },
        PropertyType::SelectionMultiple(options) => {
            let mut chosen = Vec::new();
            for item in list_items(raw) {
                match scalar_text(item) {
                    Some(s) => {
                        if !options.contains(&s) {
                            read.unknown_options.push((id, s.clone()));
                        }
                        chosen.push(s);
                    }
                    None => return unreadable(),
                }
            }
            (!chosen.is_empty()).then_some(PropertyValue::SelectionMultiple(chosen))
        }
        PropertyType::Relation { .. } => {
            let mut ids = Vec::new();
            for item in list_items(raw) {
                let Some(target) = link_text(item) else {
                    return unreadable();
                };
                match resolve_relation(&target, links) {
                    Some(leaf) => ids.push(leaf),
                    None => read.unresolved_links.push((id, target)),
                }
            }
            (!ids.is_empty()).then_some(PropertyValue::Relation(ids))
        }
    }
}

fn read_date(
    property: &Property,
    frontmatter: &dyn FrontmatterLookup,
    zone: &dyn WallClockZone,
    read: &mut RowRead,
) -> Option<PropertyValue> {
    let companion_key = instant_key(&property.name);
    let companion = frontmatter.value(&companion_key);
    let wall = match frontmatter.value(&property.name) {
        None | Some(Yaml::Null) => {
            // The value was cleared in Obsidian: its instant must go too.
            read.needs_rewrite |= companion.is_some();
            return None;
        }
        Some(value) => match scalar_text(value) {
            Some(text) => text,
            None => {
                read.unreadable.push(property.id);
                return None;
            }
        },
    };
    if wall.is_empty() {
        return None;
    }
    let instant = companion.and_then(scalar_text);
    let joined = dates::join(&wall, instant.as_deref(), zone);
    read.needs_rewrite |= joined.needs_rewrite;
    Some(PropertyValue::Date(joined.value))
}

/// The text inside a relation item: `"[[X]]"`, `"[[X|alias]]"`, an id, or
/// the nested list YAML makes of an unquoted `[[X]]`.
fn link_text(item: &Yaml) -> Option<String> {
    match item {
        Yaml::Array(outer) if outer.len() == 1 => match &outer[0] {
            Yaml::Array(inner) if inner.len() == 1 => scalar_text(&inner[0]),
            other => scalar_text(other),
        },
        other => scalar_text(other),
    }
}

fn resolve_relation(text: &str, links: &dyn RelationLinks) -> Option<Uuid> {
    let trimmed = text.trim();
    let target = match trimmed
        .strip_prefix("[[")
        .and_then(|t| t.strip_suffix("]]"))
    {
        Some(inner) => {
            let inner = inner.split('|').next().unwrap_or(inner);
            inner.split('#').next().unwrap_or(inner).trim()
        }
        None => trimmed,
    };
    links
        .resolve_link(target)
        .or_else(|| Uuid::parse_str(target).ok())
}

/// Two cell values Pinkha shows the same way (N7 empty forms, N11 instants).
pub fn values_equivalent(a: &PropertyValue, b: &PropertyValue) -> bool {
    match (canonical(a), canonical(b)) {
        (PropertyValue::Date(x), PropertyValue::Date(y)) => dates::same_date(&x, &y),
        (x, y) => x == y,
    }
}

fn canonical(value: &PropertyValue) -> PropertyValue {
    match value {
        PropertyValue::Text(s) | PropertyValue::Url(s) | PropertyValue::Date(s) if s.is_empty() => {
            PropertyValue::Empty
        }
        PropertyValue::Selection(None) => PropertyValue::Empty,
        PropertyValue::Selection(Some(s)) if s.is_empty() => PropertyValue::Empty,
        PropertyValue::SelectionMultiple(v) if v.is_empty() => PropertyValue::Empty,
        PropertyValue::Relation(v) if v.is_empty() => PropertyValue::Empty,
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::book::Property;
    use chrono::FixedOffset;

    struct Links(Vec<(Uuid, &'static str)>);

    impl RelationLinks for Links {
        fn link_target(&self, leaf_id: Uuid) -> Option<String> {
            self.0
                .iter()
                .find(|(id, _)| *id == leaf_id)
                .map(|(_, t)| t.to_string())
        }

        fn resolve_link(&self, target: &str) -> Option<Uuid> {
            self.0.iter().find(|(_, t)| *t == target).map(|(id, _)| *id)
        }
    }

    fn zone() -> FixedOffset {
        FixedOffset::east_opt(3600).unwrap()
    }

    fn sample_book() -> Book {
        Book::new(
            vec![],
            vec![
                Property::new("Titre", PropertyType::Title),
                Property::new(
                    "Auteur",
                    PropertyType::Relation {
                        book_id: Uuid::new_v4(),
                    },
                ),
                Property::new("Statut", PropertyType::Selection(vec!["Lu".into()])),
                Property::new("Genres", PropertyType::SelectionMultiple(vec!["SF".into()])),
                Property::new("Pages", PropertyType::Number),
                Property::new("Lu le", PropertyType::Date),
                Property::new("Prêté", PropertyType::Checkbox),
                Property::new("Lien", PropertyType::Url),
                Property::new("Résumé", PropertyType::Text),
                Property::new(
                    "Nombre",
                    PropertyType::Rollup {
                        relation_prop_id: Uuid::new_v4(),
                        target_prop_id: Uuid::new_v4(),
                        aggregate: crate::domain::book::Aggregate::Count,
                    },
                ),
            ],
        )
    }

    fn parse(text: &str) -> Yaml {
        yaml_rust2::YamlLoader::load_from_str(text)
            .unwrap()
            .remove(0)
    }

    #[test]
    fn writes_the_sample_row_like_the_spec() {
        let book = sample_book();
        let herbert = Uuid::new_v4();
        let links = Links(vec![(herbert, "Frank Herbert")]);
        let p = |i: usize| book.properties[i].id;
        let values = HashMap::from([
            (p(1), PropertyValue::Relation(vec![herbert])),
            (p(2), PropertyValue::Selection(Some("Lu".into()))),
            (p(3), PropertyValue::SelectionMultiple(vec!["SF".into()])),
            (p(4), PropertyValue::Number(412.0)),
            (p(5), PropertyValue::Date("2026-02-20".into())),
            (p(6), PropertyValue::Checkbox(false)),
            (p(7), PropertyValue::Url(String::new())),
        ]);
        let text: Vec<String> = row_frontmatter(&book, &values, &links)
            .iter()
            .map(|(k, v)| frontmatter_entry(k, v))
            .collect();
        assert_eq!(
            text.join("\n"),
            "Auteur:\n  - \"[[Frank Herbert]]\"\nStatut: Lu\nGenres:\n  - SF\nPages: 412\nLu le: 2026-02-20\nPrêté: false"
        );
    }

    /// Strings a plain scalar would turn into something else, in every value
    /// type that writes a string: quoted exactly as Obsidian quotes them.
    const NEED_QUOTES: [(&str, &str); 14] = [
        ("true", "\"true\""),
        ("False", "\"False\""),
        ("12", "\"12\""),
        ("-1.5", "\"-1.5\""),
        ("null", "\"null\""),
        ("~", "\"~\""),
        ("", "\"\""),
        ("#tag", "\"#tag\""),
        ("a #b", "\"a #b\""),
        ("a: b", "\"a: b\""),
        ("key:", "\"key:\""),
        ("- item", "\"- item\""),
        ("[[Dune]]", "\"[[Dune]]\""),
        ("\"Lu\"", "'\"Lu\"'"),
    ];

    /// Strings Obsidian leaves plain: they read back as the same text.
    const STAY_PLAIN: [&str; 11] = [
        "Lu",
        "À lire",
        "États-Unis",
        "naïve café",
        "📚",
        "📚 Livres",
        "2026-01-01",
        "2026-12-16T09:30",
        "yes",
        "a:b",
        "https://example.org/a?b=c#d",
    ];

    fn read_back(entry: &str) -> Yaml {
        parse(&format!("{entry}\n"))["k"].clone()
    }

    #[test]
    fn text_values_quote_only_what_plain_would_change() {
        for (value, quoted) in NEED_QUOTES {
            let entry = frontmatter_entry("k", &FrontmatterValue::Text(value.into()));
            assert_eq!(entry, format!("k: {quoted}"), "{value:?}");
            assert_eq!(read_back(&entry), Yaml::String(value.into()), "{value:?}");
        }
        for value in STAY_PLAIN {
            let entry = frontmatter_entry("k", &FrontmatterValue::Text(value.into()));
            assert_eq!(entry, format!("k: {value}"));
            assert_eq!(read_back(&entry), Yaml::String(value.into()), "{value:?}");
        }
    }

    #[test]
    fn date_values_are_strings_like_any_other() {
        for (value, quoted) in NEED_QUOTES {
            assert_eq!(
                frontmatter_entry("k", &FrontmatterValue::Date(value.into())),
                format!("k: {quoted}")
            );
        }
        for value in [
            "2026-01-01",
            "2026-12-16T09:30",
            "2026-12-16T09:30:00+01:00",
            "2026-12-16T08:30:00Z",
        ] {
            assert_eq!(
                frontmatter_entry("k", &FrontmatterValue::Date(value.into())),
                format!("k: {value}")
            );
        }
    }

    #[test]
    fn list_items_quote_like_single_values() {
        let items: Vec<FrontmatterValue> = NEED_QUOTES
            .iter()
            .map(|(v, _)| FrontmatterValue::Text(v.to_string()))
            .chain(
                STAY_PLAIN
                    .iter()
                    .map(|v| FrontmatterValue::Text(v.to_string())),
            )
            .collect();
        let entry = frontmatter_entry("k", &FrontmatterValue::List(items.clone()));
        let expected: Vec<String> = NEED_QUOTES
            .iter()
            .map(|(_, q)| format!("  - {q}"))
            .chain(STAY_PLAIN.iter().map(|v| format!("  - {v}")))
            .collect();
        assert_eq!(entry, format!("k:\n{}", expected.join("\n")));
        assert_eq!(
            read_back(&entry),
            FrontmatterValue::List(items).to_yaml(),
            "every item reads back as the same text"
        );
    }

    #[test]
    fn numbers_and_checkboxes_are_never_quoted() {
        for (n, text) in [(412.0, "412"), (-3.5, "-3.5"), (0.1, "0.1"), (-0.0, "0")] {
            let entry = frontmatter_entry("k", &FrontmatterValue::Number(n));
            assert_eq!(entry, format!("k: {text}"));
            let back = match read_back(&entry) {
                Yaml::Integer(i) => Some(i as f64),
                other => other.as_f64(),
            };
            assert_eq!(back, Some(n));
        }
        assert_eq!(
            frontmatter_entry("k", &FrontmatterValue::Checkbox(false)),
            "k: false"
        );
    }

    #[test]
    fn the_old_double_quoted_style_reads_to_the_same_values() {
        let book = sample_book();
        let herbert = Uuid::new_v4();
        let links = Links(vec![(herbert, "Frank Herbert")]);
        let old = "Auteur:\n  - \"[[Frank Herbert]]\"\nStatut: \"Lu\"\nGenres:\n  - \"SF\"\nPages: 412\nLu le: 2026-02-20\nPrêté: false\nLien: \"https://a.org\"\nRésumé: \"12\"\n";
        let new = "Auteur:\n  - \"[[Frank Herbert]]\"\nStatut: Lu\nGenres:\n  - SF\nPages: 412\nLu le: 2026-02-20\nPrêté: false\nLien: https://a.org\nRésumé: \"12\"\n";
        let old_read = read_row(&book, &parse(old), &[], &links, &zone());
        let new_read = read_row(&book, &parse(new), &[], &links, &zone());
        assert_eq!(old_read, new_read);
        assert_eq!(old_read.values.len(), 8);
        assert_eq!(
            old_read.values.get(&book.properties[8].id),
            Some(&PropertyValue::Text("12".into()))
        );
        // What Pinkha writes for these values is the new form.
        let written: Vec<String> = row_frontmatter(&book, &new_read.values, &links)
            .iter()
            .map(|(k, v)| frontmatter_entry(k, v))
            .collect();
        assert_eq!(format!("{}\n", written.join("\n")), new);
    }

    #[test]
    fn reads_the_sample_row() {
        let book = sample_book();
        let herbert = Uuid::new_v4();
        let links = Links(vec![(herbert, "Frank Herbert")]);
        let fm = parse(
            "Auteur:\n  - \"[[Frank Herbert|F. H.]]\"\n  - [[Nobody]]\nStatut: \"Lu\"\nGenres: Utopie\nPages: 412\nLu le: 2026-02-20\nPrêté: false\nRésumé: 42\nLien: ~\n",
        );
        let title = vec![InlineText {
            content: "Dune".into(),
            styles: vec![],
        }];
        let read = read_row(&book, &fm, &title, &links, &zone());
        let p = |i: usize| book.properties[i].id;
        assert_eq!(
            read.values.get(&p(0)),
            Some(&PropertyValue::Title(title.clone()))
        );
        assert_eq!(
            read.values.get(&p(1)),
            Some(&PropertyValue::Relation(vec![herbert]))
        );
        assert_eq!(read.unresolved_links, vec![(p(1), "Nobody".to_string())]);
        assert_eq!(
            read.values.get(&p(3)),
            Some(&PropertyValue::SelectionMultiple(vec!["Utopie".into()]))
        );
        assert_eq!(read.unknown_options, vec![(p(3), "Utopie".to_string())]);
        assert_eq!(read.values.get(&p(4)), Some(&PropertyValue::Number(412.0)));
        assert_eq!(
            read.values.get(&p(5)),
            Some(&PropertyValue::Date("2026-02-20".into()))
        );
        assert_eq!(
            read.values.get(&p(6)),
            Some(&PropertyValue::Checkbox(false))
        );
        assert_eq!(read.values.get(&p(7)), None);
        assert_eq!(
            read.values.get(&p(8)),
            Some(&PropertyValue::Text("42".into()))
        );
        assert_eq!(read.values.get(&p(9)), None);
        assert!(!read.needs_rewrite);
        assert!(read.unreadable.is_empty());
    }

    #[test]
    fn dates_with_a_time_take_two_keys() {
        let book = sample_book();
        let column = &book.properties[5];
        let written = write_value(
            &column.name,
            &PropertyValue::Date("2026-12-16T09:30:00+01:00".into()),
            &NoRelationLinks,
        );
        assert_eq!(
            written,
            vec![
                (
                    "Lu le".to_string(),
                    FrontmatterValue::Date("2026-12-16T09:30".into())
                ),
                (
                    "pinkha_instant_Lu le".to_string(),
                    FrontmatterValue::Date("2026-12-16T09:30:00+01:00".into())
                ),
            ]
        );
        assert!(is_row_key(&book, "pinkha_instant_Lu le"));
        assert!(!is_row_key(&book, "Titre"));
        assert!(!is_row_key(&book, "Nombre"));

        // Edited in Obsidian: the wall clock wins.
        let fm =
            parse("Lu le: 2026-12-16T10:00\npinkha_instant_Lu le: 2026-12-16T09:30:00+01:00\n");
        let read = read_row(&book, &fm, &[], &NoRelationLinks, &zone());
        assert_eq!(
            read.values.get(&column.id),
            Some(&PropertyValue::Date("2026-12-16T10:00:00+01:00".into()))
        );
        assert!(read.needs_rewrite);

        // Cleared in Obsidian, instant left behind.
        let fm = parse("pinkha_instant_Lu le: 2026-12-16T09:30:00+01:00\n");
        let read = read_row(&book, &fm, &[], &NoRelationLinks, &zone());
        assert_eq!(read.values.get(&column.id), None);
        assert!(read.needs_rewrite);
    }

    #[test]
    fn values_of_the_wrong_type_are_reported() {
        let book = sample_book();
        let fm = parse(
            "Auteur: {a: 1}\nStatut: [a]\nGenres: [{a: 1}]\nPages: many\nLu le: [x]\nPrêté: maybe\nRésumé: [x]\n",
        );
        let read = read_row(&book, &fm, &[], &NoRelationLinks, &zone());
        assert!(read.values.is_empty());
        assert_eq!(read.unreadable.len(), 7);
        let fm = parse("Pages: true\nPrêté: \"TRUE\"\nStatut: \"\"\nRésumé: \"\"\nLu le: \"\"\n");
        let read = read_row(&book, &fm, &[], &NoRelationLinks, &zone());
        assert_eq!(read.unreadable, vec![book.properties[4].id]);
        assert_eq!(
            read.values.get(&book.properties[6].id),
            Some(&PropertyValue::Checkbox(true))
        );
        let fm = parse("Pages: \" 12.5 \"\nPrêté: False\n");
        let read = read_row(&book, &fm, &[], &NoRelationLinks, &zone());
        assert_eq!(
            read.values.get(&book.properties[4].id),
            Some(&PropertyValue::Number(12.5))
        );
    }

    #[test]
    fn relations_without_an_index_use_ids() {
        let id = Uuid::new_v4();
        let written = write_value(
            "Auteur",
            &PropertyValue::Relation(vec![id]),
            &NoRelationLinks,
        );
        assert_eq!(
            written,
            vec![(
                "Auteur".to_string(),
                FrontmatterValue::List(vec![FrontmatterValue::Text(id.to_string())])
            )]
        );
        assert_eq!(
            resolve_relation(&format!("[[{id}#^x]]"), &NoRelationLinks),
            Some(id)
        );
        assert_eq!(resolve_relation("[[Nobody]]", &NoRelationLinks), None);
    }

    #[test]
    fn writes_each_value_shape() {
        let links = NoRelationLinks;
        let title = PropertyValue::Title(vec![InlineText {
            content: "T".into(),
            styles: vec![],
        }]);
        assert_eq!(
            write_value("C", &title, &links),
            vec![("C".to_string(), FrontmatterValue::Text("T".into()))]
        );
        for empty in [
            PropertyValue::Empty,
            PropertyValue::Selection(None),
            PropertyValue::Text(String::new()),
            PropertyValue::Title(vec![]),
            PropertyValue::SelectionMultiple(vec![]),
            PropertyValue::Relation(vec![]),
            PropertyValue::Date(String::new()),
        ] {
            assert!(write_value("C", &empty, &links).is_empty(), "{empty:?}");
        }
        assert_eq!(
            write_value("C", &PropertyValue::Date("someday".into()), &links),
            vec![("C".to_string(), FrontmatterValue::Text("someday".into()))]
        );
    }

    #[test]
    fn entries_follow_section_4_3() {
        let entry = |k: &str, v: FrontmatterValue| frontmatter_entry(k, &v);
        assert_eq!(
            entry("a: b", FrontmatterValue::Text("x\ny".into())),
            "\"a: b\": |-\n  x\n  y"
        );
        assert_eq!(entry("n", FrontmatterValue::Number(1.4)), "n: 1.4");
        assert_eq!(entry("n", FrontmatterValue::Number(412.0)), "n: 412");
        assert_eq!(entry("n", FrontmatterValue::Number(1e21)), "n: 1e+21");
        assert_eq!(entry("n", FrontmatterValue::Number(1.5e-7)), "n: 1.5e-7");
        assert_eq!(entry("n", FrontmatterValue::Number(f64::NAN)), "n: .nan");
        assert_eq!(
            entry("d", FrontmatterValue::Date("2026-02-20".into())),
            "d: 2026-02-20"
        );
        assert_eq!(entry("d", FrontmatterValue::Date("12".into())), "d: \"12\"");
        assert_eq!(entry("l", FrontmatterValue::List(vec![])), "l: []");
        assert_eq!(entry("c", FrontmatterValue::Checkbox(true)), "c: true");
        let yaml = FrontmatterValue::List(vec![
            FrontmatterValue::Number(2.0),
            FrontmatterValue::Checkbox(true),
            FrontmatterValue::Date("d".into()),
        ])
        .to_yaml();
        assert_eq!(yaml[0].as_f64(), Some(2.0));
        assert_eq!(yaml[1].as_bool(), Some(true));
        assert_eq!(yaml[2].as_str(), Some("d"));
    }

    #[test]
    fn equivalence_follows_n7_and_n11() {
        assert!(values_equivalent(
            &PropertyValue::Empty,
            &PropertyValue::Text(String::new())
        ));
        assert!(values_equivalent(
            &PropertyValue::Selection(None),
            &PropertyValue::Empty
        ));
        assert!(values_equivalent(
            &PropertyValue::Selection(Some(String::new())),
            &PropertyValue::Relation(vec![])
        ));
        assert!(values_equivalent(
            &PropertyValue::Date("2026-12-16T08:30:00Z".into()),
            &PropertyValue::Date("2026-12-16T09:30:00+01:00".into())
        ));
        assert!(!values_equivalent(
            &PropertyValue::Checkbox(false),
            &PropertyValue::Empty
        ));
        assert!(values_equivalent(
            &PropertyValue::SelectionMultiple(vec![]),
            &PropertyValue::Url(String::new())
        ));
    }

    #[test]
    fn lookup_works_on_a_whole_document() {
        let doc = parse("a: 1\n");
        assert_eq!(doc.value("a").and_then(Yaml::as_i64), Some(1));
        assert!(Yaml::Integer(1).value("a").is_none());
    }
}
