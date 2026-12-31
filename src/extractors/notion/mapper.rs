// ── Notion → Pinkha mapper ────────────────────────────────────────────────────
//
// Pure mapping functions: no I/O, no side effects.

use std::collections::BTreeMap;

use super::schema::{
    NotionAnnotations, NotionBlock, NotionPagePropValue, NotionPropertyDef, NotionRichText,
};
use crate::domain::book::{OPTION_COLORS, Property, PropertyType, PropertyValue};
use crate::domain::highlight;
use crate::domain::leaf::{BlockContent, InlineStyle, InlineText};
use crate::domain::table::{Cell, ColumnAlignment, Table};

// ── Book ID extraction ────────────────────────────────────────────────────

/// Normalises a Notion book ID from a full URL or a raw ID.
///
/// Accepts:
/// - `https://www.notion.so/library/MyPage-{id}?pvs=4`
/// - `https://notion.so/{id}`
/// - A bare 32-char hex string (with or without dashes).
///
/// Returns the 32-char hex string (no dashes).
pub fn extract_book_id(input: &str) -> String {
    // Strip URL prefix.
    let stripped = input
        .trim_start_matches("https://www.notion.so/")
        .trim_start_matches("https://notion.so/");

    // Drop query-string.
    let without_query = stripped.split('?').next().unwrap_or(stripped);

    // Take the last path component.
    let last_segment = without_query
        .split('/')
        .rfind(|s| !s.is_empty())
        .unwrap_or(without_query);

    // Find the trailing 32-char hex sequence (UUID without dashes after the last `-`).
    // Notion URLs look like: "My-Page-Title-{32hexchars}" or just the UUID with dashes.
    // Strategy: find a 32-hex run scanning from the right; fall back to stripping dashes.
    let hex_chars: Vec<char> = last_segment
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect();

    if hex_chars.len() >= 32 {
        // Take the last 32 hex chars (the UUID part in Notion slugs is always at the end).
        hex_chars[hex_chars.len() - 32..].iter().collect()
    } else {
        // Best-effort fallback: strip all non-hex chars.
        last_segment
            .chars()
            .filter(|c| c.is_ascii_hexdigit())
            .collect()
    }
}

// ── Rich text mapping ─────────────────────────────────────────────────────────

/// Maps a slice of Notion rich-text runs to Pinkha `InlineText` items.
///
/// Empty runs (empty `plain_text`) are filtered out.
pub fn map_rich_text(items: &[NotionRichText]) -> Vec<InlineText> {
    items
        .iter()
        .filter(|r| !r.plain_text.is_empty())
        .map(|r| {
            // Notion sends page mentions (`@PageName`) as runs with
            // `type: "mention"` and a null `href`. Recover the page id
            // from the `mention.page.id` payload and synthesise the
            // canonical Notion URL so the post-import rewrite pass can
            // swap it for the matching `pinkha://leaf/{uuid}` link.
            let href = r.href.clone().or_else(|| mention_href(r));
            let mut styles = map_annotations(&r.annotations, href.as_deref());
            if r.run_type == "equation" {
                styles.push(InlineStyle::Math);
            }
            InlineText {
                content: r.plain_text.clone(),
                styles,
            }
        })
        .collect()
}

/// Reconstructs a Notion URL from a `mention` rich-text run when one is
/// present and points to a page — used to keep `@PageName` references
/// navigable post-import.
fn mention_href(run: &NotionRichText) -> Option<String> {
    if run.run_type != "mention" {
        return None;
    }
    match run.mention.as_ref()? {
        super::schema::NotionMention::Page { page } => {
            Some(format!("https://www.notion.so/{}", page.id))
        }
        super::schema::NotionMention::Unknown => None,
    }
}

/// Converts Notion text annotations to Pinkha inline styles.
fn map_annotations(ann: &NotionAnnotations, href: Option<&str>) -> Vec<InlineStyle> {
    let mut styles = Vec::new();
    if ann.bold {
        styles.push(InlineStyle::Bold);
    }
    if ann.italic {
        styles.push(InlineStyle::Italic);
    }
    if ann.underline {
        styles.push(InlineStyle::Underline);
    }
    if ann.strikethrough {
        styles.push(InlineStyle::Strikethrough);
    }
    if ann.code {
        styles.push(InlineStyle::Code);
    }
    if let Some(color) = map_notion_color(&ann.color) {
        styles.push(InlineStyle::Color(color.to_string()));
    }
    if let Some(name) = ann.color.strip_suffix("_background") {
        styles.push(InlineStyle::Highlight(
            highlight::canonical(name).to_string(),
        ));
    }
    if let Some(url) = href {
        styles.push(InlineStyle::Link(url.to_string()));
    }
    styles
}

/// Converts a Notion colour name to a Pinkha colour name.
///
/// Returns `None` for `"default"` and for `*_background` variants.
fn map_notion_color(c: &str) -> Option<&'static str> {
    // Ignore background colours.
    if c.ends_with("_background") || c == "default" {
        return None;
    }
    match c {
        "red" => Some("red"),
        "pink" => Some("pink"),
        "orange" => Some("orange"),
        "yellow" => Some("yellow"),
        "green" => Some("green"),
        "blue" => Some("blue"),
        "purple" => Some("purple"),
        "brown" => Some("brown"),
        "gray" | "grey" => None,
        _ => None,
    }
}

// ── Block mapping ─────────────────────────────────────────────────────────────

/// Extracts the block-level colour (mapped to a Pinkha colour name) when the
/// Notion block carries one. Returns `None` for `"default"`, unknown colour
/// names, and background variants (`*_background`) — background colours are
/// not yet a first-class concept on `Block`, so we ignore them rather than
/// dropping data into the wrong field.
pub fn map_block_color(block: &NotionBlock) -> Option<String> {
    let raw: &str = match block.type_.as_str() {
        "paragraph" => block.paragraph.as_ref().map(|b| b.color.as_str()),
        "heading_1" => block.heading_1.as_ref().map(|b| b.color.as_str()),
        "heading_2" => block.heading_2.as_ref().map(|b| b.color.as_str()),
        "heading_3" => block.heading_3.as_ref().map(|b| b.color.as_str()),
        "callout" => block.callout.as_ref().map(|b| b.color.as_str()),
        "quote" => block.quote.as_ref().map(|b| b.color.as_str()),
        "to_do" => block.to_do.as_ref().map(|b| b.color.as_str()),
        "bulleted_list_item" => block.bulleted_list_item.as_ref().map(|b| b.color.as_str()),
        "numbered_list_item" => block.numbered_list_item.as_ref().map(|b| b.color.as_str()),
        "code" => block.code.as_ref().map(|b| b.color.as_str()),
        _ => None,
    }?;
    map_notion_color(raw).map(str::to_owned)
}

/// Converts a Notion block to a Pinkha `BlockContent`.
///
/// Returns `None` for block types that have no Pinkha equivalent (e.g. images,
/// toggle, column_list, …).
pub fn map_block(block: &NotionBlock) -> Option<BlockContent> {
    match block.type_.as_str() {
        "paragraph" => {
            let rt = block.paragraph.as_ref()?;
            Some(BlockContent::Text(map_rich_text(&rt.rich_text)))
        }
        "heading_1" => {
            let rt = block.heading_1.as_ref()?;
            Some(BlockContent::Heading {
                text: map_rich_text(&rt.rich_text),
                level: 1,
            })
        }
        "heading_2" => {
            let rt = block.heading_2.as_ref()?;
            Some(BlockContent::Heading {
                text: map_rich_text(&rt.rich_text),
                level: 2,
            })
        }
        "heading_3" => {
            let rt = block.heading_3.as_ref()?;
            Some(BlockContent::Heading {
                text: map_rich_text(&rt.rich_text),
                level: 3,
            })
        }
        "callout" => {
            let cb = block.callout.as_ref()?;
            let icon = cb.icon.as_ref().and_then(|i| {
                if i.type_ == "emoji" {
                    i.emoji.clone()
                } else {
                    None
                }
            });
            Some(BlockContent::Quote {
                icon,
                text: map_rich_text(&cb.rich_text),
            })
        }
        "quote" => {
            let rt = block.quote.as_ref()?;
            Some(BlockContent::Quote {
                icon: None,
                text: map_rich_text(&rt.rich_text),
            })
        }
        "to_do" => {
            let td = block.to_do.as_ref()?;
            Some(BlockContent::Todo {
                text: map_rich_text(&td.rich_text),
                done: td.checked,
            })
        }
        "bulleted_list_item" => {
            let rt = block.bulleted_list_item.as_ref()?;
            Some(BlockContent::BulletedListItem(map_rich_text(&rt.rich_text)))
        }
        "numbered_list_item" => {
            let rt = block.numbered_list_item.as_ref()?;
            Some(BlockContent::NumberedListItem(map_rich_text(&rt.rich_text)))
        }
        "equation" => Some(BlockContent::Math {
            tex: block.equation.as_ref()?.expression.clone(),
        }),
        "code" => {
            let cb = block.code.as_ref()?;
            let text = cb
                .rich_text
                .iter()
                .map(|r| r.plain_text.as_str())
                .collect::<Vec<_>>()
                .join("");
            Some(BlockContent::Code {
                language: cb.language.clone(),
                text,
            })
        }
        "divider" => Some(BlockContent::Divider),
        // A reference to an existing page (or book). Mapped to a
        // paragraph holding a single notion.so link: the post-import
        // mention-rewriting pass turns it into `pinkha://leaf/{uuid}` when
        // the target is part of the same import, and the promotion pass
        // then upgrades the sole-link paragraph into a real `Page` block.
        // Targets outside the import keep a working notion.so URL.
        "link_to_page" => {
            let target = block.link_to_page.as_ref()?;
            let id = target
                .page_id
                .as_deref()
                .or(target.database_id.as_deref())?;
            Some(BlockContent::Text(vec![InlineText {
                content: "Linked page".to_string(),
                styles: vec![InlineStyle::Link(format!(
                    "https://www.notion.so/{}",
                    id.replace('-', "")
                ))],
            }]))
        }
        _ => None,
    }
}

/// The rows of a table page, in order. Blocks of another kind are left out:
/// Notion has none there.
pub fn table_rows(blocks: &[NotionBlock]) -> Vec<Vec<Cell>> {
    blocks
        .iter()
        .filter_map(|block| block.table_row.as_ref())
        .map(|row| row.cells.iter().map(|cell| map_rich_text(cell)).collect())
        .collect()
}

/// The table with its rows. Markdown's first row is always a header: a table
/// that has none at Notion gets a blank one, and keeps all of its rows.
pub fn with_table_rows(block: &NotionBlock, mut rows: Vec<Vec<Cell>>) -> Option<Table> {
    let table = block.table.as_ref()?;
    if !table.has_column_header {
        rows.insert(0, Vec::new());
    }
    Some(Table::new(
        vec![ColumnAlignment::default(); table.table_width],
        rows,
    ))
}

// ── Property type mapping ─────────────────────────────────────────────────────

/// Converts a Notion property definition to a Pinkha `PropertyType`.
pub fn map_property_type(def: &NotionPropertyDef) -> PropertyType {
    match def.type_.as_str() {
        "title" => PropertyType::Title,
        "rich_text" => PropertyType::Text,
        "number" => PropertyType::Number,
        "checkbox" => PropertyType::Checkbox,
        "date" | "created_time" | "last_edited_time" => PropertyType::Date,
        "url" => PropertyType::Url,
        "select" => {
            let options = def
                .select
                .as_ref()
                .map(|s| s.options.iter().map(|o| o.name.clone()).collect())
                .unwrap_or_default();
            PropertyType::Selection(options)
        }
        "multi_select" => {
            let options = def
                .multi_select
                .as_ref()
                .map(|s| s.options.iter().map(|o| o.name.clone()).collect())
                .unwrap_or_default();
            PropertyType::SelectionMultiple(options)
        }
        _ => PropertyType::Text,
    }
}

/// The colours of a select's options. Notion's `default` and `gray` are an
/// option without colour.
pub fn map_option_colors(def: &NotionPropertyDef) -> BTreeMap<String, String> {
    let config = def.select.as_ref().or(def.multi_select.as_ref());
    config
        .into_iter()
        .flat_map(|config| &config.options)
        .filter_map(|option| {
            let color = option.color.as_deref()?;
            OPTION_COLORS
                .contains(&color)
                .then(|| (option.name.clone(), color.to_string()))
        })
        .collect()
}

/// Converts a Notion page property value to a Pinkha `PropertyValue`.
///
/// Returns `None` for `Unknown` variants (property types not yet modelled).
pub fn map_property_value(val: &NotionPagePropValue) -> Option<PropertyValue> {
    match val {
        NotionPagePropValue::Title { title } => Some(PropertyValue::Title(map_rich_text(title))),
        NotionPagePropValue::RichText { rich_text } => {
            let text: String = rich_text.iter().map(|r| r.plain_text.as_str()).collect();
            Some(PropertyValue::Text(text))
        }
        NotionPagePropValue::Number { number } => {
            Some(PropertyValue::Number(number.unwrap_or(0.0)))
        }
        NotionPagePropValue::Select { select } => Some(PropertyValue::Selection(
            select.as_ref().map(|s| s.name.clone()),
        )),
        NotionPagePropValue::MultiSelect { multi_select } => {
            let names = multi_select.iter().map(|s| s.name.clone()).collect();
            Some(PropertyValue::SelectionMultiple(names))
        }
        NotionPagePropValue::Date { date } => {
            let s = date.as_ref().map(|d| d.start.clone()).unwrap_or_default();
            Some(PropertyValue::Date(s))
        }
        NotionPagePropValue::Checkbox { checkbox } => Some(PropertyValue::Checkbox(*checkbox)),
        NotionPagePropValue::Url { url } => {
            Some(PropertyValue::Url(url.clone().unwrap_or_default()))
        }
        NotionPagePropValue::CreatedTime { created_time } => {
            Some(PropertyValue::Date(created_time.clone()))
        }
        NotionPagePropValue::Unknown => None,
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

/// Column names (lowercased, trimmed) that mark a Date property as the
/// book's publish date. Exact match only — substring matching would
/// hijack columns like "Due date".
const PUBLISH_SOURCE_NAMES: [&str; 9] = [
    "publication",
    "published",
    "publish date",
    "published at",
    "publication date",
    "publié",
    "publiée",
    "date de publication",
    "date",
];

/// Detects the Date column that should drive `published_at` for an
/// imported book. Returns `Some(property_id)` only when exactly one
/// Date property carries a publish-flavored name — zero or several
/// candidates means no auto-adoption (no magic on ambiguous schemas).
pub fn detect_publish_source(properties: &[Property]) -> Option<uuid::Uuid> {
    let candidates: Vec<&Property> = properties
        .iter()
        .filter(|p| matches!(p.type_, PropertyType::Date))
        .filter(|p| PUBLISH_SOURCE_NAMES.contains(&p.name.trim().to_lowercase().as_str()))
        .collect();
    match candidates.as_slice() {
        [single] => Some(single.id),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_book_id_from_url() {
        let url =
            "https://www.notion.so/library/My-Page-Title-1234567890abcdef1234567890abcdef?pvs=4";
        let id = extract_book_id(url);
        assert_eq!(id, "1234567890abcdef1234567890abcdef");
    }

    #[test]
    fn test_extract_book_id_bare() {
        let id = extract_book_id("1234567890abcdef1234567890abcdef");
        assert_eq!(id, "1234567890abcdef1234567890abcdef");
    }

    #[test]
    fn test_extract_book_id_with_dashes() {
        let id = extract_book_id("12345678-90ab-cdef-1234-567890abcdef");
        assert_eq!(id, "1234567890abcdef1234567890abcdef");
    }

    #[test]
    fn test_map_rich_text_filters_empty() {
        let items = vec![
            NotionRichText {
                plain_text: "".to_string(),
                annotations: NotionAnnotations::default(),
                href: None,
                run_type: "text".to_string(),
                mention: None,
            },
            NotionRichText {
                plain_text: "hello".to_string(),
                annotations: NotionAnnotations::default(),
                href: None,
                run_type: "text".to_string(),
                mention: None,
            },
        ];
        let result = map_rich_text(&items);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].content, "hello");
    }

    #[test]
    fn test_map_notion_color_default_is_none() {
        assert!(map_notion_color("default").is_none());
        assert!(map_notion_color("red_background").is_none());
        assert!(map_notion_color("gray").is_none());
    }

    #[test]
    fn test_map_notion_color_known() {
        assert_eq!(map_notion_color("red"), Some("red"));
        assert_eq!(map_notion_color("purple"), Some("purple"));
    }

    #[test]
    fn test_map_property_value_checkbox() {
        let val = NotionPagePropValue::Checkbox { checkbox: true };
        assert_eq!(
            map_property_value(&val),
            Some(PropertyValue::Checkbox(true))
        );
    }

    #[test]
    fn test_map_property_value_unknown_is_none() {
        let val = NotionPagePropValue::Unknown;
        assert!(map_property_value(&val).is_none());
    }

    #[test]
    fn a_table_takes_its_rows_and_keeps_them_all_without_a_header() {
        let json = |source: &str| serde_json::from_str::<NotionBlock>(source).expect("a block");
        let rows = [
            json(
                r#"{"id": "r1", "type": "table_row", "table_row": {"cells": [
                [{"plain_text": "Name", "href": null}], []]}}"#,
            ),
            json(
                r#"{"id": "r2", "type": "table_row", "table_row": {"cells": [
                [{"plain_text": "Mint", "href": null, "annotations": {"bold": true}}],
                [{"plain_text": "3", "href": null}]]}}"#,
            ),
        ];
        let table = |has_header: bool| {
            let block = json(&format!(
                r#"{{"id": "t", "type": "table", "has_children": true,
                "table": {{"table_width": 2, "has_column_header": {has_header}}}}}"#
            ));
            with_table_rows(&block, table_rows(&rows)).expect("a table")
        };
        assert_eq!(table(true).plain_text(), "Name\nMint 3");
        assert_eq!(table(true).rows()[1][0][0].styles, [InlineStyle::Bold]);
        assert_eq!(table(false).plain_text(), "\nName\nMint 3");
        assert!(table(false).has_blank_header());
    }

    #[test]
    fn inline_code_is_a_style() {
        let run: NotionRichText = serde_json::from_str(
            r#"{"plain_text": "cargo test", "href": null,
                "annotations": {"bold": true, "code": true, "color": "default"}}"#,
        )
        .expect("a Notion run");
        assert_eq!(
            map_rich_text(&[run]),
            vec![InlineText {
                content: "cargo test".into(),
                styles: vec![InlineStyle::Bold, InlineStyle::Code],
            }]
        );
    }

    #[test]
    fn equations_are_formulas() {
        let run: NotionRichText = serde_json::from_str(
            r#"{"type": "equation", "plain_text": "x^2", "href": null,
                "equation": {"expression": "x^2"},
                "annotations": {"color": "default"}}"#,
        )
        .expect("a Notion run");
        assert_eq!(map_rich_text(&[run])[0].styles, [InlineStyle::Math]);
        let block: NotionBlock = serde_json::from_str(
            r#"{"id": "e", "type": "equation", "equation": {"expression": "e=mc^2"}}"#,
        )
        .expect("a Notion block");
        assert_eq!(
            map_block(&block),
            Some(BlockContent::Math {
                tex: "e=mc^2".into()
            })
        );
    }

    // ── Block mapping tests ───────────────────────────────────────────────────

    /// Builds a `RichTextBlock` with a single plain-text run.
    fn rt_block(text: &str) -> super::super::schema::RichTextBlock {
        use super::super::schema::RichTextBlock;
        RichTextBlock {
            color: "default".into(),
            rich_text: vec![NotionRichText {
                plain_text: text.to_string(),
                annotations: NotionAnnotations::default(),
                href: None,
                run_type: "text".to_string(),
                mention: None,
            }],
        }
    }

    /// Helper: build a minimal `NotionBlock` for a given type with one rich-text run.
    fn make_rt_block(type_: &str) -> NotionBlock {
        NotionBlock {
            id: "fake-id".to_string(),
            type_: type_.to_string(),
            has_children: false,
            paragraph: if type_ == "paragraph" {
                Some(rt_block("hello"))
            } else {
                None
            },
            heading_1: if type_ == "heading_1" {
                Some(rt_block("hello"))
            } else {
                None
            },
            heading_2: if type_ == "heading_2" {
                Some(rt_block("hello"))
            } else {
                None
            },
            heading_3: if type_ == "heading_3" {
                Some(rt_block("hello"))
            } else {
                None
            },
            callout: None,
            quote: if type_ == "quote" {
                Some(rt_block("hello"))
            } else {
                None
            },
            to_do: None,
            bulleted_list_item: if type_ == "bulleted_list_item" {
                Some(rt_block("hello"))
            } else {
                None
            },
            numbered_list_item: if type_ == "numbered_list_item" {
                Some(rt_block("hello"))
            } else {
                None
            },
            code: None,
            equation: None,
            table: None,
            table_row: None,
            child_page: None,
            child_database: None,
            link_to_page: None,
        }
    }

    #[test]
    fn test_map_block_paragraph() {
        let block = make_rt_block("paragraph");
        let result = map_block(&block);
        assert!(matches!(
            result,
            Some(crate::domain::leaf::BlockContent::Text(_))
        ));
    }

    #[test]
    fn test_map_block_heading1() {
        let block = make_rt_block("heading_1");
        let result = map_block(&block);
        assert!(matches!(
            result,
            Some(crate::domain::leaf::BlockContent::Heading { level: 1, .. })
        ));
    }

    #[test]
    fn test_map_block_bulleted() {
        let block = make_rt_block("bulleted_list_item");
        let result = map_block(&block);
        assert!(matches!(
            result,
            Some(crate::domain::leaf::BlockContent::BulletedListItem(_))
        ));
    }

    #[test]
    fn test_map_block_code() {
        use super::super::schema::CodeBlock;
        let rt = NotionRichText {
            plain_text: "fn main() {}".to_string(),
            annotations: NotionAnnotations::default(),
            href: None,
            run_type: "text".to_string(),
            mention: None,
        };
        let block = NotionBlock {
            id: "fake-id".to_string(),
            type_: "code".to_string(),
            has_children: false,
            paragraph: None,
            heading_1: None,
            heading_2: None,
            heading_3: None,
            callout: None,
            quote: None,
            to_do: None,
            bulleted_list_item: None,
            numbered_list_item: None,
            child_page: None,
            child_database: None,
            table: None,
            table_row: None,
            link_to_page: None,
            code: Some(CodeBlock {
                rich_text: vec![rt],
                language: "rust".to_string(),
                color: "default".into(),
            }),
            equation: None,
        };
        let result = map_block(&block);
        match result {
            Some(crate::domain::leaf::BlockContent::Code { language, text }) => {
                assert_eq!(language, "rust");
                assert_eq!(text, "fn main() {}");
            }
            _ => panic!("expected Code block"),
        }
    }

    #[test]
    fn test_map_block_unknown() {
        let block = NotionBlock {
            id: "fake-id".to_string(),
            type_: "image".to_string(),
            has_children: false,
            paragraph: None,
            heading_1: None,
            heading_2: None,
            heading_3: None,
            callout: None,
            quote: None,
            to_do: None,
            bulleted_list_item: None,
            numbered_list_item: None,
            code: None,
            equation: None,
            table: None,
            table_row: None,
            child_page: None,
            child_database: None,
            link_to_page: None,
        };
        assert!(map_block(&block).is_none());
    }

    // ── Property type mapping tests ───────────────────────────────────────────

    #[test]
    fn test_map_property_type_number() {
        use super::super::schema::NotionPropertyDef;
        use crate::domain::book::PropertyType;
        let def = NotionPropertyDef {
            id: "abc".to_string(),
            name: "Score".to_string(),
            type_: "number".to_string(),
            select: None,
            multi_select: None,
        };
        assert_eq!(map_property_type(&def), PropertyType::Number);
    }

    // ── Additional block mapping tests ────────────────────────────────────────

    #[test]
    fn test_map_block_todo_checked() {
        use super::super::schema::TodoBlock;
        let rt = NotionRichText {
            plain_text: "task".to_string(),
            annotations: NotionAnnotations::default(),
            href: None,
            run_type: "text".to_string(),
            mention: None,
        };
        let block = NotionBlock {
            id: "fake-id".to_string(),
            type_: "to_do".to_string(),
            has_children: false,
            paragraph: None,
            heading_1: None,
            heading_2: None,
            heading_3: None,
            callout: None,
            quote: None,
            to_do: Some(TodoBlock {
                rich_text: vec![rt],
                checked: true,
                color: "default".into(),
            }),
            bulleted_list_item: None,
            numbered_list_item: None,
            code: None,
            equation: None,
            table: None,
            table_row: None,
            child_page: None,
            child_database: None,
            link_to_page: None,
        };
        let result = map_block(&block);
        assert!(matches!(
            result,
            Some(crate::domain::leaf::BlockContent::Todo { done: true, .. })
        ));
    }

    #[test]
    fn test_map_block_todo_unchecked() {
        use super::super::schema::TodoBlock;
        let rt = NotionRichText {
            plain_text: "task".to_string(),
            annotations: NotionAnnotations::default(),
            href: None,
            run_type: "text".to_string(),
            mention: None,
        };
        let block = NotionBlock {
            id: "fake-id".to_string(),
            type_: "to_do".to_string(),
            has_children: false,
            paragraph: None,
            heading_1: None,
            heading_2: None,
            heading_3: None,
            callout: None,
            quote: None,
            to_do: Some(TodoBlock {
                rich_text: vec![rt],
                checked: false,
                color: "default".into(),
            }),
            bulleted_list_item: None,
            numbered_list_item: None,
            code: None,
            equation: None,
            table: None,
            table_row: None,
            child_page: None,
            child_database: None,
            link_to_page: None,
        };
        let result = map_block(&block);
        assert!(matches!(
            result,
            Some(crate::domain::leaf::BlockContent::Todo { done: false, .. })
        ));
    }

    #[test]
    fn test_map_block_callout_with_emoji() {
        use super::super::schema::{CalloutBlock, CalloutIcon};
        let rt = NotionRichText {
            plain_text: "fire".to_string(),
            annotations: NotionAnnotations::default(),
            href: None,
            run_type: "text".to_string(),
            mention: None,
        };
        let block = NotionBlock {
            id: "fake-id".to_string(),
            type_: "callout".to_string(),
            has_children: false,
            paragraph: None,
            heading_1: None,
            heading_2: None,
            heading_3: None,
            callout: Some(CalloutBlock {
                rich_text: vec![rt],
                icon: Some(CalloutIcon {
                    type_: "emoji".to_string(),
                    emoji: Some("🔥".to_string()),
                }),
                color: "default".into(),
            }),
            quote: None,
            to_do: None,
            bulleted_list_item: None,
            numbered_list_item: None,
            code: None,
            equation: None,
            table: None,
            table_row: None,
            child_page: None,
            child_database: None,
            link_to_page: None,
        };
        let result = map_block(&block);
        match result {
            Some(crate::domain::leaf::BlockContent::Quote { icon, .. }) => {
                assert_eq!(icon, Some("🔥".to_string()));
            }
            _ => panic!("expected Quote block"),
        }
    }

    #[test]
    fn test_map_block_callout_without_icon() {
        use super::super::schema::CalloutBlock;
        let rt = NotionRichText {
            plain_text: "note".to_string(),
            annotations: NotionAnnotations::default(),
            href: None,
            run_type: "text".to_string(),
            mention: None,
        };
        let block = NotionBlock {
            id: "fake-id".to_string(),
            type_: "callout".to_string(),
            has_children: false,
            paragraph: None,
            heading_1: None,
            heading_2: None,
            heading_3: None,
            callout: Some(CalloutBlock {
                rich_text: vec![rt],
                icon: None,
                color: "default".into(),
            }),
            quote: None,
            to_do: None,
            bulleted_list_item: None,
            numbered_list_item: None,
            code: None,
            equation: None,
            table: None,
            table_row: None,
            child_page: None,
            child_database: None,
            link_to_page: None,
        };
        let result = map_block(&block);
        match result {
            Some(crate::domain::leaf::BlockContent::Quote { icon, .. }) => {
                // No icon in the Notion block → icon is None (no default injected by mapper).
                assert!(icon.is_none());
            }
            _ => panic!("expected Quote block"),
        }
    }

    #[test]
    fn test_map_block_quote() {
        use super::super::schema::RichTextBlock;
        let block = NotionBlock {
            id: "fake-id".to_string(),
            type_: "quote".to_string(),
            has_children: false,
            paragraph: None,
            heading_1: None,
            heading_2: None,
            heading_3: None,
            callout: None,
            quote: Some(RichTextBlock {
                rich_text: vec![NotionRichText {
                    plain_text: "wisdom".to_string(),
                    annotations: NotionAnnotations::default(),
                    href: None,
                    run_type: "text".to_string(),
                    mention: None,
                }],
                color: "default".into(),
            }),
            to_do: None,
            bulleted_list_item: None,
            numbered_list_item: None,
            code: None,
            equation: None,
            table: None,
            table_row: None,
            child_page: None,
            child_database: None,
            link_to_page: None,
        };
        let result = map_block(&block);
        match result {
            Some(crate::domain::leaf::BlockContent::Quote { icon, text }) => {
                assert!(icon.is_none());
                assert_eq!(text.len(), 1);
                assert_eq!(text[0].content, "wisdom");
            }
            _ => panic!("expected Quote block"),
        }
    }

    #[test]
    fn test_map_block_divider() {
        let block = NotionBlock {
            id: "fake-id".to_string(),
            type_: "divider".to_string(),
            has_children: false,
            paragraph: None,
            heading_1: None,
            heading_2: None,
            heading_3: None,
            callout: None,
            quote: None,
            to_do: None,
            bulleted_list_item: None,
            numbered_list_item: None,
            code: None,
            equation: None,
            table: None,
            table_row: None,
            child_page: None,
            child_database: None,
            link_to_page: None,
        };
        let result = map_block(&block);
        assert!(matches!(
            result,
            Some(crate::domain::leaf::BlockContent::Divider)
        ));
    }

    // ── Additional property value tests ───────────────────────────────────────

    #[test]
    fn options_bring_their_colours_and_the_default_brings_none() {
        let def: NotionPropertyDef = serde_json::from_value(serde_json::json!({
            "id": "a", "name": "Topics", "type": "multi_select",
            "multi_select": {"options": [
                {"name": "Time", "color": "purple"},
                {"name": "Trust", "color": "default"},
                {"name": "Silence", "color": "gray"},
                {"name": "Listening"}
            ]}
        }))
        .unwrap();
        let colors = map_option_colors(&def);
        assert_eq!(colors.len(), 1);
        assert_eq!(colors["Time"], "purple");
    }

    #[test]
    fn test_map_property_value_select_none() {
        // Select with no chosen option → Selection(None).
        let val = NotionPagePropValue::Select { select: None };
        assert_eq!(
            map_property_value(&val),
            Some(crate::domain::book::PropertyValue::Selection(None))
        );
    }

    #[test]
    fn test_map_property_value_multiselect() {
        use super::super::schema::SelectValue;
        let val = NotionPagePropValue::MultiSelect {
            multi_select: vec![
                SelectValue {
                    name: "a".to_string(),
                },
                SelectValue {
                    name: "b".to_string(),
                },
            ],
        };
        match map_property_value(&val) {
            Some(crate::domain::book::PropertyValue::SelectionMultiple(names)) => {
                assert_eq!(names, vec!["a", "b"]);
            }
            _ => panic!("expected SelectionMultiple"),
        }
    }

    #[test]
    fn test_map_property_value_url() {
        let val = NotionPagePropValue::Url {
            url: Some("https://example.com".to_string()),
        };
        assert_eq!(
            map_property_value(&val),
            Some(crate::domain::book::PropertyValue::Url(
                "https://example.com".to_string()
            ))
        );
    }

    // ── Additional rich text mapping tests ────────────────────────────────────

    #[test]
    fn test_map_rich_text_bold() {
        let items = vec![NotionRichText {
            plain_text: "bold text".to_string(),
            annotations: NotionAnnotations {
                bold: true,
                ..NotionAnnotations::default()
            },
            href: None,
            run_type: "text".to_string(),
            mention: None,
        }];
        let result = map_rich_text(&items);
        assert_eq!(result.len(), 1);
        assert!(
            result[0]
                .styles
                .contains(&crate::domain::leaf::InlineStyle::Bold)
        );
    }

    #[test]
    fn test_map_rich_text_color() {
        let items = vec![NotionRichText {
            plain_text: "red text".to_string(),
            annotations: NotionAnnotations {
                color: "red".to_string(),
                ..NotionAnnotations::default()
            },
            href: None,
            run_type: "text".to_string(),
            mention: None,
        }];
        let result = map_rich_text(&items);
        assert_eq!(result.len(), 1);
        assert!(
            result[0]
                .styles
                .contains(&crate::domain::leaf::InlineStyle::Color("red".to_string()))
        );
    }

    #[test]
    fn test_map_rich_text_link() {
        let url = "https://example.com";
        let items = vec![NotionRichText {
            plain_text: "click me".to_string(),
            annotations: NotionAnnotations::default(),
            href: Some(url.to_string()),
            run_type: "text".to_string(),
            mention: None,
        }];
        let result = map_rich_text(&items);
        assert_eq!(result.len(), 1);
        assert!(
            result[0]
                .styles
                .contains(&crate::domain::leaf::InlineStyle::Link(url.to_string()))
        );
    }

    // ── extract_book_id with library slug ───────────────────────────────

    #[test]
    fn test_extract_book_id_with_library() {
        // URL format: notion.so/myworkspace/Title-{32hexchars}
        let url = "https://www.notion.so/myworkspace/Title-abc123def456abc123def456abc123de";
        let id = extract_book_id(url);
        assert_eq!(id, "abc123def456abc123def456abc123de");
    }

    // ── map_block_color ──────────────────────────────────────────────────────

    fn paragraph_block_with_color(color: &str) -> NotionBlock {
        use super::super::schema::RichTextBlock;
        NotionBlock {
            id: "b1".into(),
            type_: "paragraph".into(),
            has_children: false,
            paragraph: Some(RichTextBlock {
                rich_text: vec![],
                color: color.into(),
            }),
            heading_1: None,
            heading_2: None,
            heading_3: None,
            callout: None,
            quote: None,
            to_do: None,
            bulleted_list_item: None,
            numbered_list_item: None,
            code: None,
            equation: None,
            table: None,
            table_row: None,
            child_page: None,
            child_database: None,
            link_to_page: None,
        }
    }

    #[test]
    fn map_block_color_extracts_red_from_paragraph() {
        let block = paragraph_block_with_color("red");
        assert_eq!(map_block_color(&block).as_deref(), Some("red"));
    }

    #[test]
    fn map_block_color_returns_none_for_default() {
        let block = paragraph_block_with_color("default");
        assert!(map_block_color(&block).is_none());
    }

    #[test]
    fn map_block_color_ignores_background_variants() {
        // Backgrounds aren't yet a first-class concept on Block.color — we
        // deliberately drop them rather than misclassify as text colour.
        let block = paragraph_block_with_color("red_background");
        assert!(map_block_color(&block).is_none());
    }

    #[test]
    fn map_block_color_returns_none_for_unsupported_block_type() {
        let block = NotionBlock {
            id: "b1".into(),
            type_: "unsupported_type".into(),
            has_children: false,
            paragraph: None,
            heading_1: None,
            heading_2: None,
            heading_3: None,
            callout: None,
            quote: None,
            to_do: None,
            bulleted_list_item: None,
            numbered_list_item: None,
            code: None,
            equation: None,
            table: None,
            table_row: None,
            child_page: None,
            child_database: None,
            link_to_page: None,
        };
        assert!(map_block_color(&block).is_none());
    }
}

#[cfg(test)]
mod publish_source_tests {
    use super::*;

    fn prop(name: &str, type_: PropertyType) -> Property {
        Property::new(name, type_)
    }

    #[test]
    fn detects_a_single_publish_named_date_column() {
        let props = vec![
            prop("Name", PropertyType::Title),
            prop("Publication", PropertyType::Date),
            prop("Tags", PropertyType::Text),
        ];
        assert_eq!(detect_publish_source(&props), Some(props[1].id));
    }

    #[test]
    fn name_match_is_case_insensitive_and_trimmed() {
        let props = vec![prop("  PUBLISHED AT ", PropertyType::Date)];
        assert_eq!(detect_publish_source(&props), Some(props[0].id));
    }

    #[test]
    fn ignores_publish_named_columns_that_are_not_dates() {
        let props = vec![prop("Publication", PropertyType::Text)];
        assert_eq!(detect_publish_source(&props), None);
    }

    #[test]
    fn ignores_date_columns_with_unrelated_names() {
        let props = vec![prop("Due date", PropertyType::Date)];
        assert_eq!(detect_publish_source(&props), None);
    }

    #[test]
    fn ambiguous_schemas_are_skipped() {
        let props = vec![
            prop("Publication", PropertyType::Date),
            prop("Published", PropertyType::Date),
        ];
        assert_eq!(detect_publish_source(&props), None);
    }
}

#[cfg(test)]
mod link_to_page_tests {
    use super::*;
    use crate::extractors::notion::schema::LinkToPageBlock;

    fn make_link_to_page_block(page_id: Option<&str>, book_id: Option<&str>) -> NotionBlock {
        NotionBlock {
            id: "block-1".to_string(),
            type_: "link_to_page".to_string(),
            has_children: false,
            paragraph: None,
            heading_1: None,
            heading_2: None,
            heading_3: None,
            callout: None,
            quote: None,
            to_do: None,
            bulleted_list_item: None,
            numbered_list_item: None,
            code: None,
            equation: None,
            table: None,
            table_row: None,
            child_page: None,
            child_database: None,
            link_to_page: Some(LinkToPageBlock {
                page_id: page_id.map(str::to_string),
                database_id: book_id.map(str::to_string),
            }),
        }
    }

    #[test]
    fn test_map_block_link_to_page_becomes_notion_link_paragraph() {
        let block = make_link_to_page_block(Some("12345678-90ab-cdef-1234-567890abcdef"), None);
        let result = map_block(&block);
        let Some(crate::domain::leaf::BlockContent::Text(spans)) = result else {
            panic!("expected a Text block");
        };
        assert_eq!(spans.len(), 1);
        assert!(spans[0].styles.iter().any(|st| matches!(
            st,
            InlineStyle::Link(url) if url == "https://www.notion.so/1234567890abcdef1234567890abcdef"
        )));
    }

    #[test]
    fn test_map_block_link_to_book_uses_book_id() {
        let block = make_link_to_page_block(None, Some("abcdefab-cdef-abcd-efab-cdefabcdefab"));
        let result = map_block(&block);
        assert!(matches!(
            result,
            Some(crate::domain::leaf::BlockContent::Text(_))
        ));
    }

    #[test]
    fn test_map_block_link_to_page_without_target_is_skipped() {
        let block = make_link_to_page_block(None, None);
        assert!(map_block(&block).is_none());
    }
}
