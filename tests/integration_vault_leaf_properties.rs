//! Property tests of the leaf codec (`VAULT-FORMAT.md` § 1):
//!
//! - `parse(write(f)) ≅ f` for arbitrary leaves of the domain;
//! - the writer's output is a fixed point: `write(parse(write(f))) == write(f)`;
//! - any text at all reads without panicking and is written back byte for byte;
//! - dates written in Paris and read in Montreal, across DST, are not edits.

mod vault_support;

use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;

use chrono::{DateTime, FixedOffset, SecondsFormat, TimeZone, Utc};
use pinkha::domain::callout::CalloutFold;
use pinkha::domain::leaf::{
    Block, BlockContent, ImageWidth, InlineStyle, InlineText, Leaf, ReaderSettings,
};
use pinkha::domain::place::LeafLink;
use pinkha::domain::table::{ColumnAlignment, Table};
use pinkha::domain::verse::{PassageRun, PassageVerse, RunTone, VersePassage};
use pinkha::infrastructure::vault::dates::WallClockZone;
use pinkha::infrastructure::vault::file_name::file_stem_for_title;
use pinkha::infrastructure::vault::leaf_format::equivalence::leaf_difference;
use pinkha::infrastructure::vault::leaf_format::{
    LinkTable, LinkTarget, ParseContext, ParsedLeaf, WriteContext, block_id_for_reference,
    parse_leaf, write_leaf,
};
use proptest::prelude::*;
use uuid::Uuid;
use vault_support::zones::{MONTREAL, PARIS};

const KNOWN: Uuid = Uuid::from_u128(0x1111);
const SUBPAGE: Uuid = Uuid::from_u128(0x2222);
const DEEP: Uuid = Uuid::from_u128(0x3333);
const UNKNOWN: Uuid = Uuid::from_u128(0x4444);
const BOOK: Uuid = Uuid::from_u128(0x5555);
const PATH: &str = "Folder/Note.md";

fn table() -> LinkTable {
    let mut table = LinkTable::default();
    for (id, path, title, is_subpage) in [
        (KNOWN, "Pain blanc", "Pain blanc", false),
        (SUBPAGE, "Sous page", "Sous page", true),
        (DEEP, "Recettes/Brioche", "Brioche", false),
    ] {
        table.leaves.insert(
            id,
            LinkTarget {
                path: path.into(),
                title: title.into(),
                is_subpage,
            },
        );
    }
    table.books.insert(BOOK, "Lectures.base".into());
    table
}

// ---------------------------------------------------------------- generators

/// Pieces of text chosen to hit every escape and every syntax.
fn fragment() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => prop::sample::select(vec![
            "mot", "Été", "עברית", "📕", "a1", "Pain blanc", "Brioche", "Sous page", "x", "42",
        ]),
        6 => prop::sample::select(vec![
            "*", "**", "_", "__", "~", "~~", "`", "```", "[", "]", "[[", "]]", "<", ">", "|", "#",
            "\\", "=", "==", "%", "%%", "$", "$$", "^", "^abc", "&", "&amp;", "&nbsp;", "&#32;",
            "!", "![", "(", ")", ":", ": ", "-", "- ", "+", "1.", "2)", "---", "<br>", "<u>",
            "</span>", "<!--", "-->", "[x]", "[ ]", "\"", "'", "{", "}", "@", "/", ".", ",",
            "=", "==", "🔴", "#tag", "#a/b.", "https://e.org", "www.e.org/a_b(c).", "me@e.org", "(", "»", "pinkha:", " #", "a#b",
        ]),
        3 => prop::sample::select(vec![" ", "  ", "\t", "\n", "\n\n", " \n", "\u{a0}", "\u{2003}"]),
    ]
    .prop_map(str::to_string)
}

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(fragment(), 0..7).prop_map(|parts| parts.concat())
}

fn colour() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "red", "pink", "orange", "yellow", "green", "cyan", "blue", "purple", "brown", "gray",
        "rouge", "menthe", "gris", "marron",
    ])
    .prop_map(str::to_string)
}

fn place() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "Heading",
        "Été & #1%",
        "A#B",
        "^p4k9x2",
        "#odd",
        "a|b",
        "a]]b",
        " blanks ",
        "**bold** `x`",
    ])
    .prop_map(str::to_string)
}

fn url_of(leaf: Option<Uuid>, place: String) -> String {
    LeafLink {
        leaf,
        place: Some(place),
    }
    .url()
}

fn place_in(leaf: Uuid) -> impl Strategy<Value = String> {
    place().prop_map(move |place| url_of(Some(leaf), place))
}

fn link() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(format!("pinkha://leaf/{KNOWN}")),
        Just(format!("pinkha://leaf/{SUBPAGE}")),
        Just(format!("pinkha://leaf/{DEEP}")),
        Just(format!("pinkha://leaf/{UNKNOWN}")),
        place_in(KNOWN),
        place_in(DEEP),
        place_in(UNKNOWN),
        place().prop_map(|place| url_of(None, place)),
        Just("#a b".to_string()),
        Just("#é".to_string()),
        Just("https://example.org/a?b=1".to_string()),
        Just("https://example.org/a b (c) <d> \\e".to_string()),
        Just(String::new()),
        Just("mailto:x@y.org".to_string()),
    ]
}

/// A run of styled text, or a raw run with blanks around it.
fn runs_of_one() -> impl Strategy<Value = Vec<InlineText>> {
    let styled = (
        text(),
        any::<[bool; 4]>(),
        prop::bool::weighted(0.2),
        prop::option::weighted(0.2, colour()),
        prop::option::weighted(0.25, link()),
        (
            prop::option::weighted(
                0.1,
                prop::sample::select(vec![
                    "https://e.org/a.png",
                    "_assets/x y.png",
                    "a(b)&amp;.gif",
                    "",
                ])
                .prop_map(str::to_string),
            ),
            prop::option::weighted(0.1, text()),
            prop::option::weighted(
                0.2,
                prop::sample::select(vec!["", "red", "yellow", "jaune", "gray"]),
            ),
        ),
    )
        .prop_map(
            |(content, [b, i, u, s], code, colour, link, (image, title, band))| {
                let mut styles = Vec::new();
                if b {
                    styles.push(InlineStyle::Bold);
                }
                if i {
                    styles.push(InlineStyle::Italic);
                }
                if u {
                    styles.push(InlineStyle::Underline);
                }
                if s {
                    styles.push(InlineStyle::Strikethrough);
                }
                if code {
                    styles.push(InlineStyle::Code);
                }
                styles.extend(colour.map(InlineStyle::Color));
                styles.extend(link.map(InlineStyle::Link));
                styles.extend(image.map(InlineStyle::Image));
                styles.extend(title.map(InlineStyle::Title));
                styles.extend(band.map(|name| InlineStyle::Highlight(name.into())));
                vec![InlineText { content, styles }]
            },
        );
    let raw = prop::sample::select(vec![
        "<kbd>",
        "[[Missing note]]",
        "![[img.png]]",
        "<!-- c -->",
    ])
    .prop_map(|raw| {
        let blank = || InlineText {
            content: " ".into(),
            styles: vec![],
        };
        vec![
            blank(),
            InlineText {
                content: raw.into(),
                styles: vec![InlineStyle::Raw],
            },
            blank(),
        ]
    });
    let formula = (
        tex(),
        prop::option::weighted(0.3, link()),
        prop::option::weighted(0.2, Just(InlineStyle::Bold)),
        prop::option::weighted(0.2, Just(InlineStyle::Highlight("red".into()))),
    )
        .prop_map(|(content, link, bold, band)| {
            let mut styles = vec![InlineStyle::Math];
            styles.extend(link.map(InlineStyle::Link));
            styles.extend(bold);
            styles.extend(band);
            vec![InlineText { content, styles }]
        });
    let mark = prop::sample::select(vec!["1", "42", "source"]).prop_map(|label| {
        // Apart from the next one: a mark repeated on the spot is one mark.
        vec![
            InlineText {
                content: label.into(),
                styles: vec![InlineStyle::Footnote(label.into())],
            },
            InlineText {
                content: ".".into(),
                styles: vec![],
            },
        ]
    });
    let comment = tex().prop_map(|content| {
        vec![InlineText {
            content,
            styles: vec![InlineStyle::Comment, InlineStyle::Bold],
        }]
    });
    let anything = prop_oneof![8 => styled, 1 => raw, 1 => mark, 2 => formula, 1 => comment];
    // One text in eight is a note.
    (anything, prop::bool::weighted(0.12)).prop_map(|(mut runs, is_note)| {
        if is_note {
            for run in &mut runs {
                run.styles.push(InlineStyle::Note);
            }
        }
        runs
    })
}

/// TeX with everything Markdown could take for its own.
fn tex() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop::sample::select(vec![
            "x",
            "^2",
            "_{i}",
            "\\frac{a}{b}",
            "\\|",
            "|",
            "\\",
            "\\\\",
            "$",
            "$$",
            "\\$",
            "[",
            "]",
            "<b",
            ">",
            " ",
            "\n",
            "\n\n",
            "*",
            "`",
            "5",
            "\\pi",
            "&",
            "&amp;",
            "%",
            "%%",
            "- ",
            "> ",
            "# ",
            "~~",
            "==",
            "^[",
            "```",
            "[a]: b",
            "<!--",
        ]),
        0..6,
    )
    .prop_map(|parts| parts.concat())
}

fn rich() -> impl Strategy<Value = Vec<InlineText>> {
    prop::collection::vec(runs_of_one(), 0..4).prop_map(|parts| parts.concat())
}

fn instant() -> impl Strategy<Value = String> {
    (
        1_500_000_000_i64..1_900_000_000,
        prop::sample::select(vec![0, 123_000_000, 123_456_789]),
        prop::sample::select(vec![0, 3600, 7200, -5 * 3600, 19_800]),
        any::<bool>(),
    )
        .prop_filter_map("a valid instant", |(secs, nanos, offset, use_z)| {
            let utc = Utc.timestamp_opt(secs, nanos).single()?;
            let offset = FixedOffset::east_opt(offset)?;
            let at = utc.with_timezone(&offset);
            Some(at.to_rfc3339_opts(SecondsFormat::AutoSi, use_z))
        })
}

fn optional_word() -> impl Strategy<Value = Option<String>> {
    prop::option::of(
        prop::sample::select(vec![
            "",
            "purple",
            "tranquille",
            "rtl",
            "yes",
            "1.0",
            "null",
            "a: b",
            "#x",
            " lead",
            "é",
            "1a2b3c",
        ])
        .prop_map(str::to_string),
    )
}

fn image_width() -> impl Strategy<Value = ImageWidth> {
    prop::sample::select(vec![
        ImageWidth::Small,
        ImageWidth::Medium,
        ImageWidth::Full,
        ImageWidth::Pixels(300),
        ImageWidth::Pixels(1),
        ImageWidth::Pixels(719),
    ])
}

fn asset() -> impl Strategy<Value = Option<String>> {
    prop::option::of(
        prop::sample::select(vec![
            "",
            "📕",
            "⚠️",
            "sf:book.closed.fill",
            "cover.aurora",
            "3202ea4c-9e30-4214-853c-7f78d363559a.png",
            "Images/x.jpg",
            "https://example.org/i.png",
        ])
        .prop_map(str::to_string),
    )
}

fn finite_f64() -> impl Strategy<Value = f64> {
    prop_oneof![
        any::<f64>().prop_filter("finite", |f| f.is_finite()),
        prop::sample::select(vec![0.0, 1.4, 0.6, -0.05, 1e-7, 2.5e17]),
    ]
}

fn reader() -> impl Strategy<Value = Option<ReaderSettings>> {
    prop::option::of(
        (
            any::<f32>().prop_filter("finite", |f| f.is_finite()),
            optional_word(),
            any::<[bool; 4]>(),
            [
                finite_f64(),
                finite_f64(),
                finite_f64(),
                finite_f64(),
                finite_f64(),
            ],
            prop::sample::select(vec!["settings", "dark", "light", "system", "ambient"]),
        )
            .prop_map(|(font_scale, font_family, flags, numbers, appearance)| {
                ReaderSettings {
                    font_scale,
                    font_family,
                    bold: flags[0],
                    line_spacing: numbers[0],
                    paragraph_spacing: numbers[1],
                    letter_spacing: numbers[2],
                    word_spacing: numbers[3],
                    margin_scale: numbers[4],
                    justify: flags[1],
                    theme_dark_variant: flags[2],
                    theme_appearance: appearance.to_string(),
                    custom_layout_enabled: flags[3],
                }
            }),
    )
}

fn passage() -> impl Strategy<Value = VersePassage> {
    prop::collection::vec(
        (
            1_u32..200,
            prop::collection::vec(
                prop_oneof![
                    (text(), any::<bool>(), any::<bool>()).prop_map(|(text, italic, strong)| {
                        PassageRun::Text {
                            text,
                            italic,
                            strong,
                            tone: RunTone::Plain,
                        }
                    }),
                    Just(PassageRun::Hebrew {
                        transliteration: Some("bereshit".into()),
                        hebrew: "בְּרֵאשִׁית".into(),
                    }),
                    Just(PassageRun::LineBreak),
                ],
                0..3,
            ),
        ),
        0..3,
    )
    .prop_map(|verses| VersePassage {
        book_title: "Bereshit".into(),
        book_french: None,
        unit_number: 1,
        verses: verses
            .into_iter()
            .map(|(n, runs)| PassageVerse { n, runs })
            .collect(),
        fingerprint: "f".into(),
    })
}

fn grid() -> impl Strategy<Value = Table> {
    let alignment = prop::sample::select(vec![
        ColumnAlignment::Natural,
        ColumnAlignment::Left,
        ColumnAlignment::Center,
        ColumnAlignment::Right,
    ]);
    (
        prop::collection::vec(alignment, 1..4),
        prop::collection::vec(prop::collection::vec(rich(), 0..4), 1..4),
    )
        .prop_map(|(alignments, rows)| Table::new(alignments, rows))
}

fn content() -> impl Strategy<Value = BlockContent> {
    prop_oneof![
        6 => rich().prop_map(BlockContent::Text),
        2 => (rich(), 1_u8..=6).prop_map(|(text, level)| BlockContent::Heading { text, level }),
        2 => (
            prop::option::of(prop::sample::select(vec!["", "💡", "⚠️", "sf:lightbulb.fill"])),
            rich(),
        )
            .prop_map(|(icon, text)| BlockContent::Quote {
                icon: icon.map(str::to_string),
                text,
            }),
        1 => Just(BlockContent::Divider),
        3 => (rich(), any::<bool>()).prop_map(|(text, done)| BlockContent::Todo { text, done }),
        3 => rich().prop_map(BlockContent::BulletedListItem),
        3 => rich().prop_map(BlockContent::NumberedListItem),
        2 => (
            prop::sample::select(vec!["", "rust", "c++", "we`ird", "pinkha-verse", "a\\+b", "&copy;"]),
            text(),
        )
            .prop_map(|(language, text)| BlockContent::Code {
                language: language.into(),
                text,
            }),
        2 => (
            prop::sample::select(vec!["note", "warning", "FAQ", "my-own", "tip|left"]),
            prop_oneof![4 => rich(), 1 => Just(vec![InlineText { content: "💡".into(), styles: vec![] }])],
            prop::sample::select(vec![CalloutFold::Fixed, CalloutFold::Open, CalloutFold::Closed]),
        )
            .prop_map(|(kind, title, fold)| BlockContent::Callout {
                kind: kind.into(),
                title,
                fold,
            }),
        2 => (prop::sample::select(vec!["1", "42", "source", "É-2"]), rich()).prop_map(
            |(label, text)| BlockContent::Footnote {
                label: label.into(),
                text,
            }
        ),
        2 => grid().prop_map(BlockContent::Table),
        2 => tex().prop_map(|tex| BlockContent::Math { tex }),
        2 => tex().prop_map(|text| BlockContent::Comment { text }),
        1 => Just(BlockContent::Breadcrumb),
        1 => prop::sample::select(vec![BOOK, UNKNOWN]).prop_map(|id| BlockContent::Book { id }),
        1 => prop::sample::select(vec![SUBPAGE, KNOWN, UNKNOWN])
            .prop_map(|id| BlockContent::Leaf { id }),
        1 => prop_oneof![place_in(KNOWN), place_in(UNKNOWN), place().prop_map(|p| url_of(None, p))]
            .prop_map(|url| BlockContent::Embed { url }),
        1 => (
            prop::sample::select(vec![
                "Rapport 2024-1f3a9c02.pdf",
                "Papers/a.PDF",
                "a [1]#2.pdf",
                "not a pdf",
            ]),
            prop::option::of(1_u32..500),
            prop::option::of(1_u32..2000),
        )
            .prop_map(|(file, page, height)| BlockContent::Pdf {
                file: file.into(),
                page: page.and_then(NonZeroU32::new),
                height: height.and_then(NonZeroU32::new),
            }),
        1 => (
            prop::sample::select(vec![
                "River walk-1f3a9c02.mov",
                "Clips/a.MP4",
                "a [1]#2.m4v",
                "not a video",
            ]),
            image_width(),
        )
            .prop_map(|(file, width)| BlockContent::Video {
                file: file.into(),
                width,
            }),
        1 => prop::sample::select(vec![
            "https://www.youtube.com/watch?v=1".to_string(),
            format!("pinkha://leaf/{KNOWN}"),
            format!("pinkha://leaf/{UNKNOWN}"),
            "not a url".to_string(),
            String::new(),
        ])
        .prop_map(|url| BlockContent::Embed { url }),
        1 => (
            prop::sample::select(vec![
                "3202ea4c-9e30-4214-853c-7f78d363559a.png",
                "4f2a.heic",
                "Photos/x.jpg",
                "https://e.org/a.png?x=1&copy;=2",
                "Photos/a [1].png",
            ]),
            rich(),
            image_width(),
        )
            .prop_map(|(file, caption, width)| BlockContent::Image {
                file: file.into(),
                caption,
                width,
            }),
        1 => prop::option::of(passage()).prop_map(|passage| BlockContent::Verse {
            reference: String::new(),
            passage,
        }),
        1 => prop::sample::select(vec![
            "%% a comment\n%% and text",
            "<div>\nhi\n</div>",
        ])
        .prop_map(|markdown| BlockContent::Raw {
            markdown: markdown.into(),
        }),
    ]
}

/// A block, with `id` standing for "referenced" (1) or not (0) until
/// [`finish`] gives the real ids.
fn block() -> impl Strategy<Value = Block> {
    let leaf_block = (
        content(),
        prop::option::weighted(0.15, colour()),
        prop::option::weighted(0.15, colour()),
        prop::option::weighted(0.1, prop::sample::select(vec!["", "ltr", "rtl"])),
        prop::bool::weighted(0.15),
        prop::option::weighted(
            0.2,
            prop::sample::select(vec![0_u32, 1, 2, 7, 10, 100, 999_999_999]),
        ),
        prop::option::weighted(
            0.3,
            prop::sample::select(vec!['/', '-', '>', '?', '🔥', '<', '`', '|', 'x', ']', ' ']),
        ),
    )
        .prop_map(
            |(content, color, background, direction, referenced, list_start, task_mark)| Block {
                list_start,
                task_mark,
                id: Uuid::from_u128(u128::from(referenced)),
                content,
                children: vec![],
                color,
                background_color: background,
                text_direction: direction.map(str::to_string),
            },
        );
    leaf_block.prop_recursive(3, 24, 3, |inner| {
        (inner.clone(), prop::collection::vec(inner, 0..3)).prop_map(|(mut block, children)| {
            block.children = children;
            block
        })
    })
}

#[derive(Debug)]
struct Generated {
    leaf: Leaf,
    stem: String,
    refs: HashMap<Uuid, String>,
    table: LinkTable,
}

fn generated() -> impl Strategy<Value = Generated> {
    (
        any::<u128>(),
        rich(),
        any::<bool>(),
        (asset(), asset()),
        (
            prop::option::of(instant()),
            prop::option::of(instant()),
            prop::option::of(instant()),
        ),
        prop::option::of(any::<i32>()),
        any::<bool>(),
        (
            optional_word(),
            optional_word(),
            optional_word(),
            optional_word(),
        ),
        reader(),
        prop::option::of(any::<u128>()),
        prop::collection::vec(block(), 0..6),
    )
        .prop_map(
            |(
                id,
                title,
                suffix,
                (icon, cover),
                (created, published, pinned),
                manual_order,
                locked,
                (accent, theme, direction, notion),
                reader_settings,
                shelf,
                blocks,
            )| {
                let mut leaf = Leaf::new(title);
                leaf.id = Uuid::from_u128(id);
                leaf.icon = icon;
                leaf.cover = cover;
                leaf.created_at = created;
                leaf.published_at = published.unwrap_or_default();
                leaf.pinned_at = pinned;
                leaf.manual_order = manual_order;
                leaf.locked = locked;
                leaf.accent_color = accent;
                leaf.theme = theme;
                leaf.text_direction = direction;
                leaf.notion_id = notion;
                leaf.reader_settings = reader_settings;
                leaf.shelf_id = shelf.map(Uuid::from_u128);
                leaf.blocks = blocks;
                let plain: String = leaf.title.iter().map(|r| r.content.as_str()).collect();
                let mut stem = file_stem_for_title(&plain);
                if suffix {
                    stem.push_str(" 2");
                }
                finish(leaf, stem)
            },
        )
}

/// Real ids: a referenced block takes the id its `^id` derives (§ 8.2) —
/// except inside a quote, which Obsidian cannot reference into; each verse
/// gets its own reference and its passage goes to the cache.
fn finish(mut leaf: Leaf, stem: String) -> Generated {
    let mut refs = HashMap::new();
    let mut table = table();
    let mut counter = 0_u32;
    fn walk(
        blocks: &mut [Block],
        leaf_id: Uuid,
        in_quote: bool,
        counter: &mut u32,
        refs: &mut HashMap<Uuid, String>,
        table: &mut LinkTable,
    ) {
        for block in blocks {
            *counter += 1;
            let referenced = block.id == Uuid::from_u128(1) && !in_quote;
            if referenced {
                let reference = format!("r{:05}", *counter);
                block.id = block_id_for_reference(leaf_id, &reference);
                refs.insert(block.id, reference);
            } else {
                block.id = Uuid::from_u128(0xFFFF_0000 + u128::from(*counter));
            }
            if let BlockContent::Verse { reference, passage } = &mut block.content {
                *reference = if counter.is_multiple_of(5) {
                    format!("odd ref {counter}")
                } else {
                    format!("book{counter}/unit-{counter}?v=1-2")
                };
                if let Some(passage) = passage {
                    table.passages.insert(reference.clone(), passage.clone());
                }
            }
            let quote = in_quote || matches!(block.content, BlockContent::Quote { .. });
            walk(&mut block.children, leaf_id, quote, counter, refs, table);
        }
    }
    walk(
        &mut leaf.blocks,
        leaf.id,
        false,
        &mut counter,
        &mut refs,
        &mut table,
    );
    Generated {
        leaf,
        stem,
        refs,
        table,
    }
}

// ---------------------------------------------------------------- helpers

fn write(
    g: &Generated,
    leaf: &Leaf,
    zone: &dyn WallClockZone,
    previous: Option<&ParsedLeaf>,
) -> String {
    let refs = previous.map_or(&g.refs, |p| &p.block_refs);
    let ctx = WriteContext {
        file_stem: &g.stem,
        zone,
        links: &g.table,
        block_refs: refs,
        previous: previous.map(|p| &p.source),
        deleted_at: None,
        row: None,
    };
    write_leaf(leaf, &ctx)
}

fn parse(g: &Generated, text: &str, zone: &dyn WallClockZone) -> ParsedLeaf {
    let ctx = ParseContext {
        file_stem: &g.stem,
        relative_path: PATH,
        zone,
        links: &g.table,
        shelf_id: g.leaf.shelf_id,
        parent_leaf_id: g.leaf.parent_leaf_id,
    };
    match parse_leaf(text, &ctx) {
        Ok(parsed) => parsed,
        Err(e) => panic!("written file does not read back: {e}\n{text}"),
    }
}

/// The CI seed and the case count: `vault_support::proptest_ci`.
fn config() -> ProptestConfig {
    ProptestConfig {
        max_shrink_iters: 4096,
        ..vault_support::proptest_ci::config(1024)
    }
}

// ---------------------------------------------------------------- properties

proptest! {
    #![proptest_config(config())]

    /// § 1.1: `parse(write(f)) ≅ f`, and the `^id`s come back.
    #[test]
    fn writing_then_reading_gives_an_equivalent_leaf(g in generated()) {
        let paris = PARIS;
        let text = write(&g, &g.leaf, &paris, None);
        let parsed = parse(&g, &text, &paris);
        let referenced: HashSet<Uuid> = g.refs.keys().copied().collect();
        if let Some(difference) = leaf_difference(&g.leaf, &parsed.leaf, &referenced) {
            prop_assert!(false, "{difference}\n--- file ---\n{text}");
        }
        prop_assert_eq!(&parsed.block_refs, &g.refs, "{}", text);
        prop_assert!(parsed.has_stored_id);
        prop_assert!(!parsed.edited_outside, "{}", text);
    }

    /// The writer's output is its own canonical form, and reading it back
    /// with its source returns it unchanged (§ 1.2).
    #[test]
    fn written_files_are_fixed_points(g in generated()) {
        let paris = PARIS;
        let text = write(&g, &g.leaf, &paris, None);
        let parsed = parse(&g, &text, &paris);
        let fresh = write(&g, &parsed.leaf, &paris, None);
        prop_assert_eq!(&fresh, &text);
        let kept = write(&g, &parsed.leaf, &paris, Some(&parsed));
        prop_assert_eq!(&kept, &text);
    }

    /// § 16: written in Paris, read in Montreal — at any date, across any
    /// DST change — nothing reads as edited and nothing is rewritten.
    #[test]
    fn a_change_of_zone_is_never_an_edit(g in generated()) {
        let paris = PARIS;
        let montreal = MONTREAL;
        let text = write(&g, &g.leaf, &paris, None);
        let in_montreal = parse(&g, &text, &montreal);
        prop_assert!(!in_montreal.edited_outside);
        prop_assert_eq!(write(&g, &in_montreal.leaf, &montreal, Some(&in_montreal)), text.clone());
        prop_assert_eq!(write(&g, &in_montreal.leaf, &montreal, None), text.clone());
        let back_in_paris = parse(&g, &write(&g, &in_montreal.leaf, &montreal, None), &paris);
        prop_assert_eq!(&back_in_paris.leaf.created_at, &in_montreal.leaf.created_at);
    }

    /// #454: the first line of a block, when it opens with a link whose
    /// label looks like block syntax (`[!note]` is a callout header after
    /// `> `, `[x]` a task after `- `). Narrow on purpose: the general
    /// generator meets these shapes too rarely to replay them reliably.
    #[test]
    fn a_block_that_opens_with_a_link_round_trips(
        label in prop_oneof![
            prop::sample::select(vec![
                "!", "!note", "!x|y", "!verse", "!tip] x", "!note]-", " ", "x", "X", "/", "^1",
                "[x]", "!💡", "] ", "]", "x] ",
            ]).prop_map(str::to_string),
            (fragment(), fragment()).prop_map(|(a, b)| format!("{a}{b}")),
        ],
        url in link(),
        rest in text(),
        kind in 0_u8..6,
    ) {
        let runs = vec![
            InlineText { content: label, styles: vec![InlineStyle::Link(url)] },
            InlineText { content: rest, styles: vec![] },
        ];
        let content = match kind {
            0 => BlockContent::Quote { icon: None, text: runs },
            1 => BlockContent::Quote { icon: Some("💡".into()), text: runs },
            2 => BlockContent::BulletedListItem(runs),
            3 => BlockContent::Todo { text: runs, done: false },
            4 => BlockContent::NumberedListItem(runs),
            _ => BlockContent::Text(runs),
        };
        let mut leaf = Leaf::new(vec![]);
        leaf.add_block(content);
        let g = finish(leaf, "Sans titre".into());
        let paris = PARIS;
        let text = write(&g, &g.leaf, &paris, None);
        let parsed = parse(&g, &text, &paris);
        if let Some(difference) = leaf_difference(&g.leaf, &parsed.leaf, &HashSet::new()) {
            prop_assert!(false, "{difference}\n--- file ---\n{text}");
        }
        prop_assert_eq!(write(&g, &parsed.leaf, &paris, None), text);
    }

    /// Any text at all: no panic, and an unchanged file is written back as is.
    #[test]
    fn any_text_reads_and_is_written_back_as_it_was(
        lines in prop::collection::vec(
            prop::collection::vec(
                prop_oneof![
                    fragment(),
                    prop::sample::select(vec![
                        "> ", "> [!note] 💡", "> [!verse] x", "- [ ] ", "\t", "    ", "# ", "```",
                        "~~~", "---\n", "<!-- pinkha:block color=\"red\" -->",
                        "<!-- pinkha:children -->", "<!-- /pinkha:children -->", "![[a.png|240]]", "[[Pain blanc#A#B]]", "[[#A]]", "![[#^x]]", "![[_assets/a.pdf#page=2]]",
                        "[[Sous page]]", "<https://e.org>", "^abc", "| a |", "$$", "1. ", "\r",
                    ]).prop_map(str::to_string),
                ],
                0..6,
            ).prop_map(|parts| parts.concat()),
            0..12,
        ),
        frontmatter in prop::sample::select(vec![
            "", "---\n---\n", "---\nid: 01859c1b-7f0f-4025-af35-b6ef2e213f06\n---\n",
            "---\ntags:\n  - a\n# c\ncreated: 2026-12-16T09:30\n---\n", "---\n{\"a\": 1}\n---\n",
        ]),
    ) {
        let text = format!("{frontmatter}{}", lines.join("\n"));
        let g = finish(Leaf::new(vec![]), "Note".into());
        let paris = PARIS;
        let ctx = ParseContext {
            file_stem: "Note",
            relative_path: PATH,
            zone: &paris,
            links: &g.table,
            shelf_id: None,
            parent_leaf_id: None,
        };
        let Ok(parsed) = parse_leaf(&text, &ctx) else {
            return Ok(());
        };
        let again = write(&g, &parsed.leaf, &paris, Some(&parsed));
        prop_assert_eq!(&again, &text);
        // Re-encoding what was read never panics either.
        let _ = write(&g, &parsed.leaf, &paris, None);
    }
}

#[test]
fn dst_edges_in_both_zones_are_stable() {
    let paris = PARIS;
    let montreal = MONTREAL;
    // Around the 2026 changes in Europe (29 March, 25 October) and America
    // (8 March, 1 November).
    for utc in [
        "2026-03-29T00:59:59Z",
        "2026-03-29T01:00:00Z",
        "2026-10-25T00:30:00Z",
        "2026-10-25T01:30:00Z",
        "2026-03-08T06:59:00Z",
        "2026-03-08T07:00:00Z",
        "2026-11-01T05:30:00Z",
        "2026-11-01T06:30:00Z",
    ] {
        let mut leaf = Leaf::new(vec![]);
        leaf.created_at = Some(utc.to_string());
        leaf.published_at = DateTime::parse_from_rfc3339(utc)
            .map(|d| (d + chrono::Duration::days(180)).to_rfc3339())
            .unwrap_or_default();
        let g = finish(leaf, "Sans titre".into());
        for (write_zone, read_zone) in [(&paris, &montreal), (&montreal, &paris)] {
            let text = write(&g, &g.leaf, write_zone, None);
            let read = parse(&g, &text, read_zone);
            assert!(!read.edited_outside, "{utc}\n{text}");
            assert_eq!(write(&g, &read.leaf, read_zone, None), text, "{utc}");
            assert_eq!(
                leaf_difference(&g.leaf, &read.leaf, &HashSet::new()),
                None,
                "{utc}"
            );
        }
    }
}

#[test]
fn a_note_without_a_stored_instant_takes_the_offset_of_the_zone_that_reads_it() {
    let g = finish(Leaf::new(vec![]), "Note".into());
    let text = "---\ncreated: 2026-07-01T10:30\n---\n\nTexte.\n";
    let paris = PARIS;
    let montreal = MONTREAL;
    let first = parse(&g, text, &paris);
    assert_eq!(
        first.leaf.created_at.as_deref(),
        Some("2026-07-01T10:30:00+02:00")
    );
    // Once written, the offset is fixed: Montreal reads the same instant.
    let written = write(&g, &first.leaf, &montreal, None);
    assert!(
        written.contains("created: 2026-07-01T10:30\npinkha_created: 2026-07-01T10:30:00+02:00")
    );
    let later = parse(&g, &written, &montreal);
    assert_eq!(later.leaf.created_at, first.leaf.created_at);
    assert!(!later.edited_outside);
}
