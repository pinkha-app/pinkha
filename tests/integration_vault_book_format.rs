//! The `.base` codec against the files Obsidian 1.15.1 actually wrote
//! (VAULT-FORMAT § 15, § 17).
//!
//! `fixtures/vault_book/pinkha/` holds the sample books as the spec wrote
//! them; `fixtures/vault_book/obsidian/` holds the same files after Obsidian
//! opened them on 2026-12-16 — its normalised form, byte for byte.

use pinkha::domain::book::{
    Aggregate, Book, DateGranularity, DateGrouping, DateGroupingSource, Filter, FilterCondition,
    Order, Property, PropertyType, PropertyValue, ShownInLeaf, Sort, View, ViewType,
};
use pinkha::domain::leaf::InlineText;
use pinkha::infrastructure::vault::book_format::obsidian::normalise;
use pinkha::infrastructure::vault::book_format::yaml::{emit, load};
use pinkha::infrastructure::vault::book_format::{
    BaseContext, ForeignColumns, InlineMarkdown, ParsedBase, base_meaning_eq, parse_base,
    should_write, write_base,
};
use uuid::Uuid;

const PINKHA_LECTURES: &str = include_str!("fixtures/vault_book/pinkha/Lectures.base");
const PINKHA_AUTEURS: &str = include_str!("fixtures/vault_book/pinkha/Auteurs.base");
const OBSIDIAN_LECTURES: &str = include_str!("fixtures/vault_book/obsidian/Lectures.base");
const OBSIDIAN_AUTEURS: &str = include_str!("fixtures/vault_book/obsidian/Auteurs.base");

fn uuid(s: &str) -> Uuid {
    Uuid::parse_str(s).unwrap()
}

fn text(s: &str) -> Vec<InlineText> {
    vec![InlineText {
        content: s.to_string(),
        styles: vec![],
    }]
}

fn auteurs() -> Book {
    parse_base(PINKHA_AUTEURS, &BaseContext::new("Auteurs"))
        .unwrap()
        .book
}

fn parse_lectures(text: &str) -> ParsedBase {
    let books = vec![auteurs()];
    let ctx = BaseContext::new("Lectures").with_foreign(&books);
    parse_base(text, &ctx).unwrap()
}

fn write_lectures(book: &Book, parsed: &ParsedBase) -> String {
    let books = vec![auteurs()];
    let ctx = BaseContext::new("Lectures").with_foreign(&books);
    write_base(book, &ctx, Some(&parsed.extras))
}

/// What Obsidian does on open: parse, normalise, write.
fn obsidian_rewrite(text: &str) -> String {
    emit(&normalise(&load(text).unwrap()))
}

// ---------------------------------------------------------------------------
// Golden: Pinkha writes exactly what Obsidian would.
// ---------------------------------------------------------------------------

#[test]
fn golden_lectures_from_pinkhas_form() {
    let parsed = parse_lectures(PINKHA_LECTURES);
    assert_eq!(write_lectures(&parsed.book, &parsed), OBSIDIAN_LECTURES);
}

#[test]
fn golden_lectures_from_obsidians_form() {
    let parsed = parse_lectures(OBSIDIAN_LECTURES);
    assert_eq!(write_lectures(&parsed.book, &parsed), OBSIDIAN_LECTURES);
}

#[test]
fn golden_auteurs_from_both_forms() {
    let ctx = BaseContext::new("Auteurs");
    for source in [PINKHA_AUTEURS, OBSIDIAN_AUTEURS] {
        let parsed = parse_base(source, &ctx).unwrap();
        assert_eq!(
            write_base(&parsed.book, &ctx, Some(&parsed.extras)),
            OBSIDIAN_AUTEURS
        );
    }
}

#[test]
fn golden_auteurs_from_the_model_alone() {
    let book = Book {
        id: uuid("d741d561-0000-45aa-89a5-1953c8f4b997"),
        title: text("Auteurs"),
        cover: None,
        icon: Some("✍️".into()),
        description: vec![],
        locked: false,
        published_at_source: None,
        properties: vec![
            Property {
                id: uuid("8b8dba0f-0000-4c05-984b-9dca6067d326"),
                name: "Nom".into(),
                type_: PropertyType::Title,
                in_leaf: ShownInLeaf::WhenFilled,
                option_colors: Default::default(),
            },
            Property {
                id: uuid("0ae63752-0000-49c5-afab-28962f0c83cf"),
                name: "Pays".into(),
                type_: PropertyType::Text,
                in_leaf: ShownInLeaf::WhenFilled,
                option_colors: Default::default(),
            },
        ],
        entries: vec![],
        views: vec![View {
            id: uuid("771cc769-0000-4040-9224-b3bc7199bf5b"),
            name: "Tous".into(),
            type_: ViewType::Table,
            filters: vec![],
            sorts: vec![],
            date_grouping: None,
        }],
        created_at: Some("2026-01-10T08:00:00Z".into()),
        notion_id: None,
        manual_order: None,
        active_view_id: None,
        next_book_id: None,
        hides_properties_in_leaves: false,
    };
    let ctx = BaseContext::new("Auteurs");
    assert_eq!(write_base(&book, &ctx, None), OBSIDIAN_AUTEURS);
}

#[test]
fn obsidian_rewrite_is_a_no_op_on_the_fixtures() {
    for fixture in [OBSIDIAN_LECTURES, OBSIDIAN_AUTEURS] {
        assert_eq!(obsidian_rewrite(fixture), fixture);
    }
    // And it is exactly what Obsidian did to Pinkha's originals.
    assert_eq!(obsidian_rewrite(PINKHA_LECTURES), OBSIDIAN_LECTURES);
    assert_eq!(obsidian_rewrite(PINKHA_AUTEURS), OBSIDIAN_AUTEURS);
}

// ---------------------------------------------------------------------------
// Both forms read the same; nothing to write between them.
// ---------------------------------------------------------------------------

#[test]
fn both_forms_give_the_same_book() {
    let from_pinkha = parse_lectures(PINKHA_LECTURES).book;
    let from_obsidian = parse_lectures(OBSIDIAN_LECTURES).book;
    assert_eq!(from_pinkha, from_obsidian);
    assert_eq!(
        auteurs(),
        parse_base(OBSIDIAN_AUTEURS, &BaseContext::new("Auteurs"))
            .unwrap()
            .book
    );
}

#[test]
fn should_write_is_none_between_the_two_forms() {
    let books = vec![auteurs()];
    let ctx = BaseContext::new("Lectures").with_foreign(&books);
    let book = parse_lectures(PINKHA_LECTURES).book;
    assert_eq!(should_write(Some(OBSIDIAN_LECTURES), &book, &ctx), Ok(None));
    assert_eq!(should_write(Some(PINKHA_LECTURES), &book, &ctx), Ok(None));
    assert!(base_meaning_eq(PINKHA_LECTURES, OBSIDIAN_LECTURES));
    assert!(base_meaning_eq(PINKHA_AUTEURS, OBSIDIAN_AUTEURS));

    let mut changed = book.clone();
    changed.views[0].name = "Tout".into();
    let text = should_write(Some(OBSIDIAN_LECTURES), &changed, &ctx).unwrap();
    assert!(text.is_some_and(|t| t.contains("name: Tout")));
}

#[test]
fn the_sample_reads_as_the_spec_describes() {
    let book = parse_lectures(PINKHA_LECTURES).book;
    assert_eq!(book.id, uuid("a6bb40cb-0000-4db1-aa74-bb571c1fe1db"));
    assert_eq!(book.title, text("Lectures"));
    assert_eq!(book.icon.as_deref(), Some("📚"));
    assert_eq!(book.cover.as_deref(), Some("cover.forest"));
    assert_eq!(
        book.description,
        text("Les livres lus, en cours et *à lire*.")
    );
    assert_eq!(book.created_at.as_deref(), Some("2026-01-10T08:00:00Z"));
    let lu_le = uuid("bb3ec169-0000-48f0-b69d-41aaf1699f22");
    assert_eq!(book.published_at_source, Some(lu_le));
    assert_eq!(book.properties.len(), 8);
    assert_eq!(
        book.properties[7].type_,
        PropertyType::Rollup {
            relation_prop_id: uuid("b16c2704-0000-4aee-b8c1-d34ebfac6c44"),
            // `target: Nom`, resolved in the Auteurs book.
            target_prop_id: uuid("8b8dba0f-0000-4c05-984b-9dca6067d326"),
            aggregate: Aggregate::Count,
        }
    );
    let [tous, statut, a_lire, calendrier, essai] = &book.views[..] else {
        panic!("five views expected");
    };
    assert_eq!(tous.type_, ViewType::Table);
    assert_eq!(
        tous.sorts,
        vec![Sort::manual_then_creation(lu_le, Order::Descending)]
    );
    assert_eq!(
        tous.date_grouping,
        Some(DateGrouping {
            source: DateGroupingSource::Published,
            granularity: DateGranularity::YearMonth,
            ascending: false,
        })
    );
    let statut_id = uuid("9cf40adb-0000-4883-b832-0b02d97529e7");
    assert_eq!(
        statut.type_,
        ViewType::Kanban {
            group_by: statut_id
        }
    );
    let titre = uuid("01859c1b-0000-4025-af35-b6ef2e213f07");
    assert_eq!(
        statut.sorts,
        vec![Sort::by_property(titre, Order::Ascending)]
    );
    assert_eq!(
        a_lire.filters,
        vec![
            Filter {
                property_id: statut_id,
                condition: FilterCondition::Equal(PropertyValue::Selection(Some("À lire".into()))),
            },
            Filter {
                property_id: uuid("2225fe1c-0000-4f81-8ecf-77d23b6e4a91"),
                condition: FilterCondition::Contains("SF".into()),
            },
            Filter {
                property_id: uuid("b16c2704-0000-4aee-b8c1-d34ebfac6c44"),
                condition: FilterCondition::IsFilled,
            },
        ]
    );
    assert_eq!(calendrier.type_, ViewType::Calendar { property_id: lu_le });
    // `note["Lu le"]` in a native sort is, for Obsidian, a property literally
    // named `note["Lu le"]`: no column, so no sort Pinkha can model. It stays
    // in the file as written.
    assert!(essai.sorts.is_empty());
}

// ---------------------------------------------------------------------------
// Unknown keys survive.
// ---------------------------------------------------------------------------

#[test]
fn unknown_keys_are_preserved_on_rewrite() {
    let source = "plugin_top: {a: 1}\npinkha:\n  id: 3a3b3c3d-0000-4000-8000-000000000001\n  plugin_inner: kept\n  schema:\n    - id: 3a3b3c3d-0000-4000-8000-000000000002\n      name: Nom\n      type: title\n      note: mine\nfilters:\n  and:\n    - file.folder == \"Livres\"\n    - file.ext == \"md\"\n    - file.hasTag(\"lu\")\nformulas:\n  double: Pages * 2\nproperties:\n  file.name:\n    width: 200\n    displayName: Nom\n  formula.double:\n    displayName: Deux fois\nsummaries:\n  total: values.length\nviews:\n  - type: table\n    name: Tous\n    limit: 10\n    pinkha_id: 3a3b3c3d-0000-4000-8000-000000000003\n    plugin_view: [x, y]\n";
    let ctx = BaseContext::new("Livres");
    let parsed = parse_base(source, &ctx).unwrap();
    let mut book = parsed.book.clone();
    book.views[0].name = "Tout".into();
    book.icon = Some("📖".into());
    let written = write_base(&book, &ctx, Some(&parsed.extras));
    assert_eq!(
        written,
        "plugin_top:\n  a: 1\npinkha:\n  id: 3a3b3c3d-0000-4000-8000-000000000001\n  icon: 📖\n  plugin_inner: kept\n  schema:\n    - id: 3a3b3c3d-0000-4000-8000-000000000002\n      name: Nom\n      type: title\n      note: mine\nsummaries:\n  total: values.length\nfilters:\n  and:\n    - file.folder == \"Livres\"\n    - file.ext == \"md\"\n    - file.hasTag(\"lu\")\nformulas:\n  double: Pages * 2\nproperties:\n  file.name:\n    width: 200\n    displayName: Nom\n  formula.double:\n    displayName: Deux fois\nviews:\n  - type: table\n    name: Tout\n    limit: 10\n    pinkha_id: 3a3b3c3d-0000-4000-8000-000000000003\n    plugin_view:\n      - x\n      - y\n"
    );
    assert_eq!(obsidian_rewrite(&written), written);
}

#[test]
fn filters_pinkha_cannot_model_are_kept() {
    let source = "pinkha:\n  id: 3a3b3c3d-0000-4000-8000-000000000001\n  schema:\n    - id: 3a3b3c3d-0000-4000-8000-000000000002\n      name: Statut\n      type: text\nviews:\n  - type: table\n    name: A\n    filters:\n      and:\n        - note.Statut == \"Lu\"\n        - file.mtime > now() - \"1 week\"\n    pinkha_id: 3a3b3c3d-0000-4000-8000-000000000003\n  - type: table\n    name: B\n    filters:\n      or:\n        - note.Statut == \"Lu\"\n    pinkha_id: 3a3b3c3d-0000-4000-8000-000000000004\n";
    let ctx = BaseContext::new("L");
    let parsed = parse_base(source, &ctx).unwrap();
    let statut = parsed.book.properties[0].id;
    assert_eq!(parsed.book.views[0].filters.len(), 1);
    assert!(parsed.book.views[1].filters.is_empty());
    let mut book = parsed.book.clone();
    book.views[0].filters[0].condition = FilterCondition::IsEmpty;
    book.views[1].filters.push(Filter {
        property_id: statut,
        condition: FilterCondition::Contains("x".into()),
    });
    let written = write_base(&book, &ctx, Some(&parsed.extras));
    assert!(written.contains(
        "    filters:\n      and:\n        - note.Statut.isEmpty()\n        - file.mtime > now() - \"1 week\"\n"
    ));
    assert!(written.contains(
        "    filters:\n      and:\n        - note.Statut.contains(\"x\")\n        - or:\n            - note.Statut == \"Lu\"\n"
    ));
}

// ---------------------------------------------------------------------------
// Views
// ---------------------------------------------------------------------------

fn book_with(properties: Vec<Property>, views: Vec<View>) -> Book {
    let mut book = Book::new(text("Journal"), properties);
    book.views = views;
    book
}

fn view(name: &str, type_: ViewType) -> View {
    View::new(name, type_)
}

#[test]
fn the_calendar_view_round_trips_as_a_table() {
    let date = Property::new("Le jour", PropertyType::Date);
    let calendar = view(
        "Calendrier",
        ViewType::Calendar {
            property_id: date.id,
        },
    );
    let book = book_with(
        vec![Property::new("Titre", PropertyType::Title), date],
        vec![calendar],
    );
    let ctx = BaseContext::new("Journal");
    let written = write_base(&book, &ctx, None);
    assert!(written.contains("  - type: table\n    name: Calendrier\n"));
    assert!(written.contains("    pinkha_view: calendar\n    pinkha_date: Le jour\n"));
    assert!(!written.contains("type: calendar"));
    assert_eq!(parse_base(&written, &ctx).unwrap().book, book);

    // O9-B, `type: calendar`, reads as a calendar too, and is repaired.
    let option_b = written.replace(
        "  - type: table\n    name: Calendrier\n",
        "  - type: calendar\n    name: Calendrier\n",
    );
    let option_b = option_b.replace("    pinkha_view: calendar\n", "");
    let parsed = parse_base(&option_b, &ctx).unwrap();
    assert_eq!(parsed.book, book);
    assert_eq!(
        write_base(&parsed.book, &ctx, Some(&parsed.extras)),
        written
    );
}

#[test]
fn view_types_and_kanban_groups() {
    let title = Property::new("Titre", PropertyType::Title);
    let status = Property::new("Statut", PropertyType::Selection(vec![]));
    let views = vec![
        view("L", ViewType::List),
        view("G", ViewType::Gallery),
        view(
            "K",
            ViewType::Kanban {
                group_by: status.id,
            },
        ),
        view("T", ViewType::Kanban { group_by: title.id }),
    ];
    let book = book_with(vec![title, status], views);
    let ctx = BaseContext::new("Journal");
    let written = write_base(&book, &ctx, None);
    assert!(written.contains("  - type: list\n    name: L\n"));
    assert!(written.contains("  - type: cards\n    name: G\n"));
    assert!(written.contains("  - type: kanban\n    name: K\n    groupBy:\n      property: Statut\n      direction: ASC\n"));
    assert!(written.contains("    groupBy:\n      property: file.name\n"));
    let parsed = parse_base(&written, &ctx).unwrap();
    assert_eq!(parsed.book, book);

    // A direction chosen in Obsidian survives a type change and back.
    let desc = written.replacen("direction: ASC", "direction: DESC", 1);
    let parsed = parse_base(&desc, &ctx).unwrap();
    let mut changed = parsed.book.clone();
    changed.views[2].type_ = ViewType::Kanban {
        group_by: book.properties[0].id,
    };
    let rewritten = write_base(&changed, &ctx, Some(&parsed.extras));
    assert!(rewritten.contains("    groupBy:\n      property: file.name\n      direction: DESC\n"));
    changed.views[2].type_ = ViewType::Table;
    let rewritten = write_base(&changed, &ctx, Some(&parsed.extras));
    assert!(rewritten.contains("  - type: table\n    name: K\n    order:"));
}

#[test]
fn unknown_view_types_are_kept() {
    let source = "pinkha:\n  id: 3a3b3c3d-0000-4000-8000-000000000001\nviews:\n  - type: map\n    name: Carte\n    pinkha_id: 3a3b3c3d-0000-4000-8000-000000000003\n  - type: kanban\n    name: K\n    groupBy:\n      property: formula.x\n      direction: ASC\n    pinkha_id: 3a3b3c3d-0000-4000-8000-000000000004\n";
    let ctx = BaseContext::new("L");
    let parsed = parse_base(source, &ctx).unwrap();
    assert_eq!(parsed.book.views[0].type_, ViewType::Table);
    assert_eq!(parsed.book.views[1].type_, ViewType::Table);
    let mut book = parsed.book.clone();
    book.views[0].name = "Carte 2".into();
    let written = write_base(&book, &ctx, Some(&parsed.extras));
    assert!(written.contains("  - type: map\n    name: Carte 2\n"));
    assert!(written.contains("    groupBy:\n      property: formula.x\n"));
}

#[test]
fn property_sorts_go_native_and_pinkha_sources_go_to_pinkha_sort() {
    let title = Property::new("Titre", PropertyType::Title);
    let pages = Property::new("Pages", PropertyType::Number);
    let read = Property::new("Lu le", PropertyType::Date);
    let mut native = view("Native", ViewType::Table);
    native.sorts = vec![
        Sort::by_property(pages.id, Order::Ascending),
        Sort::by_property(title.id, Order::Descending),
        Sort::by_property(read.id, Order::Descending),
    ];
    let mut mixed = view("Mixed", ViewType::Table);
    mixed.sorts = vec![
        Sort::manual_then_creation(read.id, Order::Descending),
        Sort::by_property(pages.id, Order::Ascending),
        Sort::by_creation(Order::Ascending),
        Sort::by_published(Order::Descending),
    ];
    let book = book_with(vec![title, pages.clone(), read], vec![native, mixed]);
    let ctx = BaseContext::new("Journal");
    let written = write_base(&book, &ctx, None);
    assert!(written.contains(
        "    sort:\n      - property: Pages\n        direction: ASC\n      - property: file.name\n        direction: DESC\n      - property: Lu le\n        direction: DESC\n"
    ));
    assert!(written.contains("    sort:\n      - property: Pages\n        direction: ASC\n"));
    assert!(written.contains(
        "    pinkha_sort:\n      - property: Lu le\n        source: manual_then_created\n        order: descending\n      - property: Pages\n        source: property\n        order: ascending\n      - source: created\n        order: ascending\n      - source: published\n        order: descending\n"
    ));
    let parsed = parse_base(&written, &ctx).unwrap();
    assert_eq!(parsed.book, book);

    // The sort changed in Obsidian: its native sort wins.
    let changed_in_obsidian = written.replacen(
        "    sort:\n      - property: Pages\n        direction: ASC\n    pinkha_id",
        "    sort:\n      - property: Pages\n        direction: DESC\n    pinkha_id",
        1,
    );
    assert_ne!(changed_in_obsidian, written);
    let reparsed = parse_base(&changed_in_obsidian, &ctx).unwrap();
    assert_eq!(
        reparsed.book.views[1].sorts,
        vec![Sort::by_property(pages.id, Order::Descending)]
    );
    // And the next write does not fight it.
    assert_eq!(
        should_write(Some(&changed_in_obsidian), &reparsed.book, &ctx),
        Ok(None)
    );
}

#[test]
fn date_grouping_on_a_column() {
    let day = Property::new("Jour", PropertyType::Date);
    let mut v = view("Par mois", ViewType::List);
    v.date_grouping = Some(DateGrouping {
        source: DateGroupingSource::Property(day.id),
        granularity: DateGranularity::Month,
        ascending: true,
    });
    let mut w = view("Par jour", ViewType::List);
    w.date_grouping = Some(DateGrouping {
        source: DateGroupingSource::Created,
        granularity: DateGranularity::Day,
        ascending: false,
    });
    let mut y = view("Par an", ViewType::List);
    y.date_grouping = Some(DateGrouping {
        source: DateGroupingSource::Published,
        granularity: DateGranularity::Year,
        ascending: false,
    });
    let book = book_with(vec![day], vec![v, w, y]);
    let ctx = BaseContext::new("Journal");
    let written = write_base(&book, &ctx, None);
    assert!(written.contains("    pinkha_date_grouping:\n      source: Jour\n      granularity: month\n      ascending: true\n"));
    assert_eq!(parse_base(&written, &ctx).unwrap().book, book);

    let mut changed = book.clone();
    changed.views[0].date_grouping = None;
    let parsed = parse_base(&written, &ctx).unwrap();
    let rewritten = write_base(&changed, &ctx, Some(&parsed.extras));
    assert!(!rewritten.contains("source: Jour"));
}

// ---------------------------------------------------------------------------
// Schema changes
// ---------------------------------------------------------------------------

#[test]
fn a_column_rename_follows_through_the_base() {
    let parsed = parse_lectures(OBSIDIAN_LECTURES);
    let mut book = parsed.book.clone();
    let statut = book
        .properties
        .iter_mut()
        .find(|p| p.name == "Statut")
        .unwrap();
    statut.name = "État".into();
    let auteur = book
        .properties
        .iter_mut()
        .find(|p| p.name == "Auteur")
        .unwrap();
    auteur.name = "Écrit par".into();
    let written = write_lectures(&book, &parsed);
    // Schema, kanban group, view columns, filters, formula.
    assert!(written.contains("      name: État\n"));
    assert!(written.contains("    groupBy:\n      property: État\n"));
    assert!(written.contains("      - État\n"));
    assert!(written.contains("        - note[\"État\"] == \"À lire\"\n"));
    assert!(
        written.contains("        - \"!note[\\\"Écrit par\\\"].isEmpty()\"\n")
            || written.contains("        - '!note[\"Écrit par\"].isEmpty()'\n")
    );
    assert!(written.contains("  nombre_auteurs: note[\"Écrit par\"].length\n"));
    assert!(written.contains("      relation: Écrit par\n"));
    assert!(!written.contains("Statut"));
    let reparsed = parse_lectures(&written);
    assert_eq!(reparsed.book, book);
    assert_eq!(obsidian_rewrite(&written), written);
}

#[test]
fn columns_come_and_go() {
    let parsed = parse_lectures(OBSIDIAN_LECTURES);
    let mut book = parsed.book.clone();
    // Delete the rollup (and its formula), and Genres; add a column and a
    // second Count rollup.
    let auteur = book
        .properties
        .iter()
        .find(|p| p.name == "Auteur")
        .unwrap()
        .id;
    book.properties
        .retain(|p| p.name != "Nombre d'auteurs" && p.name != "Genres");
    book.properties
        .push(Property::new("Note", PropertyType::Number));
    book.properties.push(Property::new(
        "Combien",
        PropertyType::Rollup {
            relation_prop_id: auteur,
            target_prop_id: uuid("8b8dba0f-0000-4c05-984b-9dca6067d326"),
            aggregate: Aggregate::Count,
        },
    ));
    book.properties.push(Property::new(
        "Total",
        PropertyType::Rollup {
            relation_prop_id: auteur,
            target_prop_id: uuid("8b8dba0f-0000-4c05-984b-9dca6067d326"),
            aggregate: Aggregate::Sum,
        },
    ));
    let written = write_lectures(&book, &parsed);
    assert!(!written.contains("nombre_auteurs"));
    assert!(!written.contains("Genres"));
    assert!(written.contains("  combien: Auteur.length\n"));
    assert!(
        written
            .contains("  pinkha_publication: if(note[\"Lu le\"], note[\"Lu le\"], note.created)\n")
    );
    assert!(written.contains("  formula.combien:\n    displayName: Combien\n"));
    // Every view gains the new columns; the Sum rollup has nothing to show.
    assert_eq!(written.matches("      - Note\n").count(), 5);
    assert_eq!(written.matches("      - formula.combien\n").count(), 5);
    assert!(written.contains("      aggregate: sum\n"));
    let reparsed = parse_lectures(&written);
    assert_eq!(reparsed.book, book);
}

#[test]
fn the_title_lives_in_pinkha_only_when_the_folder_cannot_carry_it() {
    struct Stars;
    impl InlineMarkdown for Stars {
        fn markdown_of(&self, runs: &[InlineText]) -> String {
            runs.iter()
                .map(|r| {
                    if r.styles.is_empty() {
                        r.content.clone()
                    } else {
                        format!("**{}**", r.content)
                    }
                })
                .collect()
        }

        fn runs_of(&self, markdown: &str) -> Vec<InlineText> {
            match markdown
                .strip_prefix("**")
                .and_then(|m| m.strip_suffix("**"))
            {
                Some(bold) => vec![InlineText {
                    content: bold.into(),
                    styles: vec![pinkha::domain::leaf::InlineStyle::Bold],
                }],
                None => text(markdown),
            }
        }
    }
    let mut book = Book::new(
        vec![InlineText {
            content: "Lectures".into(),
            styles: vec![pinkha::domain::leaf::InlineStyle::Bold],
        }],
        vec![],
    );
    book.description = text("Une description");
    book.locked = true;
    book.notion_id = Some("abc".into());
    let ctx = BaseContext::new("Lectures").with_inline(&Stars);
    let written = write_base(&book, &ctx, None);
    assert!(written.contains("  title: \"**Lectures**\"\n"), "{written}");
    assert!(written.contains("  description: Une description\n  locked: true\n"));
    assert!(written.contains("  notion_id: abc\n"));
    assert_eq!(parse_base(&written, &ctx).unwrap().book, book);
}

#[test]
fn rollup_targets_without_their_book_keep_their_name() {
    // No foreign book known: `target: Nom` resolves to a provisional id,
    // and a rewrite keeps the name as written.
    let ctx = BaseContext::new("Lectures");
    let parsed = parse_base(OBSIDIAN_LECTURES, &ctx).unwrap();
    let written = write_base(&parsed.book, &ctx, Some(&parsed.extras));
    assert_eq!(written, OBSIDIAN_LECTURES);
    // A new book without the target's book writes the id.
    let fresh = write_base(&parsed.book, &ctx, None);
    let ForeignTarget(target) = foreign_target(&parsed.book);
    assert!(fresh.contains(&format!("      target: {target}\n")));
}

struct ForeignTarget(Uuid);

fn foreign_target(book: &Book) -> ForeignTarget {
    book.properties
        .iter()
        .find_map(|p| match p.type_ {
            PropertyType::Rollup { target_prop_id, .. } => Some(ForeignTarget(target_prop_id)),
            _ => None,
        })
        .unwrap()
}

#[test]
fn foreign_columns_resolve_by_name() {
    let books = vec![auteurs()];
    let foreign: &dyn ForeignColumns = &books;
    let auteurs_id = uuid("d741d561-0000-45aa-89a5-1953c8f4b997");
    assert_eq!(
        foreign.column_id(auteurs_id, "Pays"),
        Some(uuid("0ae63752-0000-49c5-afab-28962f0c83cf"))
    );
}

#[test]
fn native_sorts_on_what_is_not_a_column_are_kept() {
    let source = "pinkha:\n  id: 3a3b3c3d-0000-4000-8000-000000000001\n  schema:\n    - id: 3a3b3c3d-0000-4000-8000-000000000002\n      name: Pages\n      type: number\nviews:\n  - type: table\n    name: A\n    sort:\n      - property: file.mtime\n        direction: DESC\n      - property: Pages\n        direction: ASC\n    pinkha_id: 3a3b3c3d-0000-4000-8000-000000000003\n";
    let ctx = BaseContext::new("L");
    let parsed = parse_base(source, &ctx).unwrap();
    let pages = parsed.book.properties[0].id;
    assert_eq!(
        parsed.book.views[0].sorts,
        vec![Sort::by_property(pages, Order::Ascending)]
    );
    let mut book = parsed.book.clone();
    book.views[0].sorts = vec![Sort::by_property(pages, Order::Descending)];
    let written = write_base(&book, &ctx, Some(&parsed.extras));
    assert!(written.contains(
        "    sort:\n      - property: Pages\n        direction: DESC\n      - property: file.mtime\n        direction: DESC\n"
    ));
}

#[test]
fn the_colours_of_the_options_survive_the_file() {
    let ctx = BaseContext::new("Auteurs");
    let mut book = parse_base(OBSIDIAN_AUTEURS, &ctx).unwrap().book;
    let mut country = Property::new(
        "Region",
        PropertyType::Selection(vec!["North: far".into(), "South".into()]),
    );
    country
        .option_colors
        .insert("North: far".into(), "blue".into());
    book.properties.push(country);
    let written = write_base(&book, &ctx, None);
    assert_eq!(
        parse_base(&written, &ctx).unwrap().book.properties,
        book.properties
    );
    // The last colour taken away leaves nothing behind in the file.
    let parsed = parse_base(&written, &ctx).unwrap();
    book.properties[2].option_colors.clear();
    assert!(!write_base(&book, &ctx, Some(&parsed.extras)).contains("option_colors"));
}
