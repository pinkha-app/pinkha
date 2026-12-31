//! Property tests of the book codec: arbitrary books round-trip through a
//! `.base`, arbitrary cell values through a frontmatter, and nothing is
//! rewritten that did not change (VAULT-FORMAT § 1.1, § 16, § 17).

mod vault_support;

use std::collections::HashMap;

use chrono::{DateTime, FixedOffset, NaiveDate, TimeZone};
use pinkha::domain::book::{
    Aggregate, Book, DateGranularity, DateGrouping, DateGroupingSource, Filter, FilterCondition,
    Order, Property, PropertyType, PropertyValue, ShownInLeaf, Sort, View, ViewType,
};
use pinkha::domain::leaf::InlineText;
use pinkha::infrastructure::vault::book_format::obsidian::normalise;
use pinkha::infrastructure::vault::book_format::yaml::{emit, load};
use pinkha::infrastructure::vault::book_format::{
    BaseContext, RelationLinks, frontmatter_entry, parse_base, read_row, should_write,
    validate_column_name, values_equivalent, write_base,
};
use proptest::prelude::*;
use uuid::Uuid;

const FOLDER: &str = "Livres";

fn plain(s: String) -> Vec<InlineText> {
    if s.is_empty() {
        vec![]
    } else {
        vec![InlineText {
            content: s,
            styles: vec![],
        }]
    }
}

fn any_uuid() -> impl Strategy<Value = Uuid> {
    any::<u128>().prop_map(Uuid::from_u128)
}

/// Text in the domain of § 1.1: no `\r`, no control character but `\n`, `\t`.
fn any_text() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-zA-Z0-9 éÀ'\"#:\\-\\[\\]{}*!|>%@`,?.]{0,16}",
        "\\PC{0,12}",
        Just("true".to_string()),
        Just("12".to_string()),
        Just("a\nb".to_string()),
        Just(" x\t".to_string()),
    ]
    .prop_map(|s| s.replace('\r', ""))
}

fn non_empty_text() -> impl Strategy<Value = String> {
    any_text().prop_filter("non-empty", |s| !s.trim().is_empty())
}

fn column_name() -> impl Strategy<Value = String> {
    prop_oneof![
        "[A-Za-zé][A-Za-z0-9 é_.'\\-]{0,10}",
        "\\PC{1,8}",
        Just("file".to_string()),
        Just("note.x".to_string()),
        Just("Lu le".to_string()),
    ]
    .prop_filter("a usable column name", |n| {
        n.trim() == n && !n.is_empty() && Uuid::parse_str(n).is_err()
    })
}

fn finite() -> impl Strategy<Value = f64> {
    prop_oneof![
        any::<f64>().prop_filter("finite", |f| f.is_finite()),
        (-1000i32..1000).prop_map(f64::from),
        Just(0.1),
    ]
}

#[derive(Debug, Clone)]
enum Kind {
    Title,
    Text,
    Number,
    Selection(Vec<String>),
    Multiple(Vec<String>),
    Date,
    Checkbox,
    Url,
    Relation(Uuid),
    Rollup(Uuid, u8),
}

fn kind() -> impl Strategy<Value = Kind> {
    prop_oneof![
        Just(Kind::Title),
        Just(Kind::Text),
        Just(Kind::Number),
        prop::collection::vec(non_empty_text(), 0..3).prop_map(Kind::Selection),
        prop::collection::vec(non_empty_text(), 0..3).prop_map(Kind::Multiple),
        Just(Kind::Date),
        Just(Kind::Checkbox),
        Just(Kind::Url),
        any_uuid().prop_map(Kind::Relation),
        (any_uuid(), 0u8..5).prop_map(|(t, a)| Kind::Rollup(t, a)),
    ]
}

fn columns() -> impl Strategy<Value = Vec<Property>> {
    prop::collection::vec((any_uuid(), column_name(), kind()), 0..6).prop_map(|raw| {
        let mut properties: Vec<Property> = Vec::new();
        let mut has_title = false;
        for (id, name, kind) in raw {
            let taken = properties
                .iter()
                .any(|p| p.name.to_lowercase() == name.to_lowercase());
            let book = Book::new(vec![], properties.clone());
            if taken || validate_column_name(&book, &name, None).is_err() {
                continue;
            }
            let relation = properties
                .iter()
                .find(|p| matches!(p.type_, PropertyType::Relation { .. }))
                .map(|p| p.id);
            let type_ = match kind {
                Kind::Title if has_title => PropertyType::Text,
                Kind::Title => {
                    has_title = true;
                    PropertyType::Title
                }
                Kind::Text => PropertyType::Text,
                Kind::Number => PropertyType::Number,
                Kind::Selection(o) => PropertyType::Selection(o),
                Kind::Multiple(o) => PropertyType::SelectionMultiple(o),
                Kind::Date => PropertyType::Date,
                Kind::Checkbox => PropertyType::Checkbox,
                Kind::Url => PropertyType::Url,
                Kind::Relation(book_id) => PropertyType::Relation { book_id },
                Kind::Rollup(target, a) => PropertyType::Rollup {
                    relation_prop_id: relation.unwrap_or(target),
                    target_prop_id: target,
                    aggregate: [
                        Aggregate::Count,
                        Aggregate::Sum,
                        Aggregate::Average,
                        Aggregate::Min,
                        Aggregate::Max,
                    ][a as usize]
                        .clone(),
                },
            };
            let in_leaf = [
                ShownInLeaf::WhenFilled,
                ShownInLeaf::Always,
                ShownInLeaf::Never,
            ][name.len() % 3];
            // Every other option has a colour.
            let option_colors = match &type_ {
                PropertyType::Selection(o) | PropertyType::SelectionMultiple(o) => o
                    .iter()
                    .step_by(2)
                    .map(|option| (option.clone(), "blue".to_string()))
                    .collect(),
                _ => Default::default(),
            };
            properties.push(Property {
                id,
                name,
                type_,
                in_leaf,
                option_colors,
            });
        }
        properties
    })
}

/// A value of the shape a filter on this column reads back as.
fn filter_value(type_: &PropertyType) -> BoxedStrategy<PropertyValue> {
    let empty = Just(PropertyValue::Empty);
    match type_ {
        PropertyType::Title => prop_oneof![
            empty,
            any_text().prop_map(|s| PropertyValue::Title(plain(s)))
        ]
        .boxed(),
        PropertyType::Selection(_) => prop_oneof![
            empty,
            any_text().prop_map(|s| PropertyValue::Selection(Some(s)))
        ]
        .boxed(),
        PropertyType::Url => any_text().prop_map(PropertyValue::Url).boxed(),
        PropertyType::Date => any_text().prop_map(PropertyValue::Date).boxed(),
        PropertyType::Number => finite().prop_map(PropertyValue::Number).boxed(),
        PropertyType::Checkbox => any::<bool>().prop_map(PropertyValue::Checkbox).boxed(),
        PropertyType::SelectionMultiple(_) => prop::collection::vec(any_text(), 0..3)
            .prop_map(PropertyValue::SelectionMultiple)
            .boxed(),
        PropertyType::Relation { .. } => prop::collection::vec(any_uuid(), 0..3)
            .prop_map(PropertyValue::Relation)
            .boxed(),
        _ => any_text().prop_map(PropertyValue::Text).boxed(),
    }
}

fn views(properties: Vec<Property>) -> BoxedStrategy<Vec<View>> {
    let ids: Vec<Uuid> = properties.iter().map(|p| p.id).collect();
    let pick = move || -> BoxedStrategy<Option<usize>> {
        if ids.is_empty() {
            Just(None).boxed()
        } else {
            (0..ids.len()).prop_map(Some).boxed()
        }
    };
    let props = properties.clone();
    let filter = {
        let props = props.clone();
        pick().prop_flat_map(move |i| -> BoxedStrategy<Option<Filter>> {
            let Some(i) = i else {
                return Just(None).boxed();
            };
            let p = props[i].clone();
            prop_oneof![
                filter_value(&p.type_).prop_map(FilterCondition::Equal),
                any_text().prop_map(FilterCondition::Contains),
                Just(FilterCondition::IsEmpty),
                Just(FilterCondition::IsFilled),
            ]
            .prop_map(move |condition| {
                Some(Filter {
                    property_id: p.id,
                    condition,
                })
            })
            .boxed()
        })
    };
    let order = || prop_oneof![Just(Order::Ascending), Just(Order::Descending)];
    let sort = {
        let props = props.clone();
        (pick(), 0u8..4, order()).prop_map(move |(i, source, order)| {
            let column = i.map(|i| props[i].id);
            match (source, column) {
                (0, Some(id)) => Some(Sort::by_property(id, order)),
                (1, Some(id)) => Some(Sort::manual_then_creation(id, order)),
                (2, _) => Some(Sort::by_creation(order)),
                (3, _) => Some(Sort::by_published(order)),
                _ => None,
            }
        })
    };
    let grouping = {
        let props = props.clone();
        (pick(), 0u8..3, 0u8..4, any::<bool>(), any::<bool>()).prop_map(
            move |(i, source, granularity, ascending, present)| {
                let source = match (source, i) {
                    (0, _) => DateGroupingSource::Created,
                    (1, _) => DateGroupingSource::Published,
                    (_, Some(i)) => DateGroupingSource::Property(props[i].id),
                    (_, None) => DateGroupingSource::Created,
                };
                present.then(|| DateGrouping {
                    source,
                    granularity: [
                        DateGranularity::Year,
                        DateGranularity::Month,
                        DateGranularity::YearMonth,
                        DateGranularity::Day,
                    ][granularity as usize],
                    ascending,
                })
            },
        )
    };
    let view_type = {
        let props = props.clone();
        (0u8..5, pick(), any_uuid()).prop_map(move |(t, i, dangling)| match (t, i) {
            (0, _) => ViewType::List,
            (1, _) => ViewType::Table,
            (2, _) => ViewType::Gallery,
            (3, i) => ViewType::Kanban {
                group_by: i.map(|i| props[i].id).unwrap_or(dangling),
            },
            (_, Some(i)) => ViewType::Calendar {
                property_id: props[i].id,
            },
            (_, None) => ViewType::Table,
        })
    };
    let view = (
        any_uuid(),
        non_empty_text(),
        view_type,
        prop::collection::vec(filter, 0..3),
        prop::collection::vec(sort, 0..4),
        grouping,
    )
        .prop_map(|(id, name, type_, filters, sorts, date_grouping)| View {
            id,
            name,
            type_,
            filters: filters.into_iter().flatten().collect(),
            sorts: sorts.into_iter().flatten().collect(),
            date_grouping,
        });
    prop::collection::vec(view, 1..4).boxed()
}

fn optional_text() -> impl Strategy<Value = Option<String>> {
    prop::option::of(non_empty_text())
}

fn books() -> impl Strategy<Value = Book> {
    columns()
        .prop_flat_map(|properties| {
            let source = if properties.is_empty() {
                Just(None).boxed()
            } else {
                prop::option::of(0..properties.len()).boxed()
            };
            (Just(properties.clone()), views(properties), source)
        })
        .prop_flat_map(|(properties, views, source)| {
            (
                any_uuid(),
                prop_oneof![Just(FOLDER.to_string()), any_text()],
                any_text(),
                (
                    optional_text(),
                    optional_text(),
                    optional_text(),
                    optional_text(),
                ),
                (any::<bool>(), prop::option::of(0i32..10_000)),
                Just((properties, views, source)),
            )
        })
        .prop_map(
            |(
                id,
                title,
                description,
                (icon, cover, created, notion),
                (locked, manual_order),
                (properties, views, source),
            )| Book {
                id,
                title: plain(title),
                cover,
                icon,
                description: plain(description),
                locked,
                published_at_source: source.map(|i| properties[i].id),
                properties,
                entries: vec![],
                created_at: created,
                notion_id: notion,
                manual_order,
                // The last active view travels in `pinkha.active_view`;
                // half the books remember one.
                active_view_id: views.last().map(|v| v.id).filter(|_| locked),
                hides_properties_in_leaves: locked,
                next_book_id: manual_order.map(|n| Uuid::from_u128(n as u128)),
                views,
            },
        )
}

proptest! {
    #![proptest_config(vault_support::proptest_ci::config(256))]

    /// § 1.1 for books: `parse(write(b)) = b`.
    #[test]
    fn books_round_trip(book in books()) {
        let ctx = BaseContext::new(FOLDER);
        let text = write_base(&book, &ctx, None);
        let parsed = parse_base(&text, &ctx);
        prop_assert!(parsed.is_ok(), "{:?}\n{text}", parsed.err());
        let parsed = parsed.unwrap();
        prop_assert_eq!(&parsed.book, &book, "{}", text);
        // Rewriting what was read changes nothing, byte for byte.
        prop_assert_eq!(write_base(&parsed.book, &ctx, Some(&parsed.extras)), text.clone());
    }

    /// § 17: Obsidian's rewrite on open is a no-op, and Pinkha does not
    /// write a file whose meaning it would not change.
    #[test]
    fn no_write_loop(book in books()) {
        let ctx = BaseContext::new(FOLDER);
        let text = write_base(&book, &ctx, None);
        let obsidian = emit(&normalise(&load(&text).unwrap()));
        prop_assert_eq!(&obsidian, &text);
        prop_assert_eq!(should_write(Some(&text), &book, &ctx), Ok(None));
    }

    /// A change of meaning is written, and reads back.
    #[test]
    fn changes_are_written(book in books(), name in non_empty_text()) {
        let ctx = BaseContext::new(FOLDER);
        let text = write_base(&book, &ctx, None);
        let mut changed = book.clone();
        prop_assume!(changed.views[0].name != name);
        changed.views[0].name = name;
        let written = should_write(Some(&text), &changed, &ctx).unwrap();
        prop_assert!(written.is_some());
        let reread = parse_base(&written.unwrap(), &ctx).unwrap();
        prop_assert_eq!(reread.book, changed);
    }
}

// ---------------------------------------------------------------------------
// Cell values
// ---------------------------------------------------------------------------

struct Links(Vec<(Uuid, String)>);

impl RelationLinks for Links {
    fn link_target(&self, leaf_id: Uuid) -> Option<String> {
        self.0
            .iter()
            .find(|(id, _)| *id == leaf_id)
            .map(|(_, t)| t.clone())
    }

    fn resolve_link(&self, target: &str) -> Option<Uuid> {
        self.0.iter().find(|(_, t)| t == target).map(|(id, _)| *id)
    }
}

fn instant() -> impl Strategy<Value = String> {
    (
        0i64..4_000_000_000,
        -12i32..14,
        prop::sample::select(vec![0, 30, 45]),
        any::<bool>(),
    )
        .prop_map(|(secs, hours, minutes, utc)| {
            let offset = FixedOffset::east_opt(hours * 3600 + hours.signum() * minutes * 60)
                .unwrap_or(FixedOffset::east_opt(0).unwrap());
            let t: DateTime<FixedOffset> = offset.timestamp_opt(secs, 0).unwrap();
            if utc {
                t.to_utc()
                    .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
            } else {
                t.to_rfc3339()
            }
        })
}

fn date_value() -> impl Strategy<Value = String> {
    prop_oneof![
        (1i32..9999, 1u32..13, 1u32..29).prop_map(|(y, m, d)| {
            NaiveDate::from_ymd_opt(y, m, d)
                .unwrap()
                .format("%Y-%m-%d")
                .to_string()
        }),
        instant(),
        Just("someday".to_string()),
    ]
}

/// A value of the column's own type.
fn cell(type_: &PropertyType, linked: Vec<Uuid>) -> BoxedStrategy<PropertyValue> {
    match type_ {
        PropertyType::Text => any_text().prop_map(PropertyValue::Text).boxed(),
        PropertyType::Url => any_text().prop_map(PropertyValue::Url).boxed(),
        PropertyType::Number => finite().prop_map(PropertyValue::Number).boxed(),
        PropertyType::Checkbox => any::<bool>().prop_map(PropertyValue::Checkbox).boxed(),
        PropertyType::Selection(_) => prop::option::of(any_text())
            .prop_map(PropertyValue::Selection)
            .boxed(),
        PropertyType::SelectionMultiple(_) => prop::collection::vec(any_text(), 0..4)
            .prop_map(PropertyValue::SelectionMultiple)
            .boxed(),
        PropertyType::Date => date_value().prop_map(PropertyValue::Date).boxed(),
        PropertyType::Relation { .. } => {
            let pool = prop::sample::select(linked).boxed();
            prop::collection::vec(prop_oneof![pool, any_uuid()], 0..4)
                .prop_map(PropertyValue::Relation)
                .boxed()
        }
        _ => Just(PropertyValue::Empty).boxed(),
    }
}

fn value_book() -> Book {
    Book::new(
        vec![],
        vec![
            Property::new("Titre", PropertyType::Title),
            Property::new("Résumé", PropertyType::Text),
            Property::new("Pages", PropertyType::Number),
            Property::new("Statut", PropertyType::Selection(vec!["Lu".into()])),
            Property::new("Genres", PropertyType::SelectionMultiple(vec![])),
            Property::new("Lu le", PropertyType::Date),
            Property::new("Prêté", PropertyType::Checkbox),
            Property::new("Lien", PropertyType::Url),
            Property::new(
                "Auteur",
                PropertyType::Relation {
                    book_id: Uuid::nil(),
                },
            ),
        ],
    )
}

fn linked() -> Vec<(Uuid, String)> {
    vec![
        (Uuid::from_u128(1), "Frank Herbert".into()),
        (Uuid::from_u128(2), "Auteurs/Ursula K. Le Guin".into()),
    ]
}

fn rows() -> impl Strategy<Value = HashMap<Uuid, PropertyValue>> {
    let book = value_book();
    let pool: Vec<Uuid> = linked().into_iter().map(|(id, _)| id).collect();
    let cells: Vec<BoxedStrategy<(Uuid, PropertyValue)>> = book
        .properties
        .iter()
        .map(|p| {
            let id = p.id;
            cell(&p.type_, pool.clone())
                .prop_map(move |v| (id, v))
                .boxed()
        })
        .collect();
    cells.prop_map(|pairs| pairs.into_iter().collect())
}

fn frontmatter(book: &Book, values: &HashMap<Uuid, PropertyValue>, links: &Links) -> String {
    pinkha::infrastructure::vault::book_format::row_frontmatter(book, values, links)
        .iter()
        .map(|(k, v)| frontmatter_entry(k, v))
        .collect::<Vec<_>>()
        .join("\n")
}

proptest! {
    #![proptest_config(vault_support::proptest_ci::config(512))]

    /// Every type's values survive the frontmatter (N7, N11), and an
    /// untouched row needs no rewrite in any time zone (§ 16).
    #[test]
    fn values_round_trip(values in rows(), hours in -11i32..14) {
        let book = value_book();
        let links = Links(linked());
        let text = frontmatter(&book, &values, &links);
        let doc = yaml_rust2::YamlLoader::load_from_str(&format!("{text}\n"));
        prop_assert!(doc.is_ok(), "{text}");
        let doc = doc.unwrap();
        let fm = doc.first().cloned().unwrap_or(yaml_rust2::Yaml::Null);
        let fm = match fm {
            yaml_rust2::Yaml::Null => yaml_rust2::Yaml::Hash(Default::default()),
            other => other,
        };
        let zone = FixedOffset::east_opt(hours * 3600).unwrap();
        let read = read_row(&book, &fm, &[], &links, &zone);
        prop_assert!(!read.needs_rewrite, "{text}");
        prop_assert!(read.unreadable.is_empty(), "{text}");
        for p in &book.properties[1..] {
            let written = values.get(&p.id).cloned().unwrap_or(PropertyValue::Empty);
            let back = read.values.get(&p.id).cloned().unwrap_or(PropertyValue::Empty);
            prop_assert!(values_equivalent(&written, &back), "{}: {:?} → {:?}\n{}", p.name, written, back, text);
        }
    }
}
