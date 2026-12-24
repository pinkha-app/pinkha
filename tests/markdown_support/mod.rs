//! The examples of the CommonMark and GitHub Flavored Markdown specs, and a
//! common shape to compare what they expect with what Pinkha reads.
//!
//! A spec example gives its result as HTML. HTML nests styles
//! (`<em>a <strong>b</strong></em>`), Pinkha lists them on each run, so both
//! sides are flattened to the same thing: block tags, and text whose
//! characters carry a set of styles. What the two cannot disagree on is left
//! out: `<p>` (a tight list has none), `<br>` against a soft break (Obsidian
//! and Pinkha show both as a line break), styles on blanks (N3).

#![allow(dead_code)]

use std::collections::BTreeSet;

use pinkha::domain::leaf::{Block, BlockContent, InlineStyle, InlineText, list_numbers};
use pinkha::domain::table::ColumnAlignment;
use pinkha::infrastructure::vault::leaf_format::{
    LinkTable, ParseContext, ParsedLeaf, WriteContext, parse_leaf, write_leaf,
};
use serde::Deserialize;

use crate::vault_support::zones::PARIS;

#[derive(Debug, Deserialize)]
pub struct Example {
    pub section: String,
    pub example: u32,
    pub markdown: String,
    pub html: String,
}

pub fn commonmark() -> Vec<Example> {
    load(include_str!("../fixtures/markdown/commonmark-0.31.2.json"))
}

pub fn github() -> Vec<Example> {
    load(include_str!(
        "../fixtures/markdown/gfm-0.29-extensions.json"
    ))
}

fn load(json: &str) -> Vec<Example> {
    serde_json::from_str(json).expect("spec fixture")
}

/// The frontmatter every vault file has, so that an example starting with
/// `---` is not read as one.
const FRONTMATTER: &str = "---\nid: 01859c1b-7f0f-4025-af35-b6ef2e213f06\n---\n\n";

pub fn file_of(markdown: &str) -> String {
    format!("{FRONTMATTER}{markdown}")
}

pub fn read(file: &str) -> ParsedLeaf {
    parse_leaf(
        file,
        &ParseContext {
            file_stem: "Exemple",
            relative_path: "Exemple.md",
            zone: &PARIS,
            links: &LinkTable::default(),
            shelf_id: None,
            parent_leaf_id: None,
        },
    )
    .expect("a Markdown file always reads")
}

/// `with_source`: written over the file it was read from, or from nothing.
pub fn write(parsed: &ParsedLeaf, with_source: bool) -> String {
    write_leaf(
        &parsed.leaf,
        &WriteContext {
            file_stem: "Exemple",
            zone: &PARIS,
            links: &LinkTable::default(),
            block_refs: &parsed.block_refs,
            previous: with_source.then_some(&parsed.source),
            deleted_at: None,
            row: None,
        },
    )
}

/// How much of what was read is kept as source text instead of understood.
pub fn holds_raw(blocks: &[Block]) -> bool {
    blocks.iter().any(|b| {
        matches!(&b.content, BlockContent::Raw { markdown } if !is_definitions(markdown))
            || b.content
                .rich_texts()
                .into_iter()
                .flatten()
                .any(|r| r.styles.contains(&InlineStyle::Raw))
            || holds_raw(&b.children)
    })
}

/// Where reference links lead: nothing shows it, so nothing is missing when
/// it is kept as source.
fn is_definitions(markdown: &str) -> bool {
    markdown.trim_start().starts_with('[') && markdown.contains("]:")
}

type Styles = BTreeSet<String>;

/// Block tags and styled characters, in reading order.
#[derive(Default)]
struct Shape {
    items: Vec<Item>,
}

enum Item {
    Tag(String),
    Char(char, Styles),
}

impl Shape {
    fn tag(&mut self, tag: impl Into<String>) {
        self.items.push(Item::Tag(tag.into()));
    }

    fn text(&mut self, text: &str, styles: &Styles) {
        self.items
            .extend(text.chars().map(|c| Item::Char(c, styles.clone())));
    }

    /// Blanks collapsed and unstyled, except in a code block.
    fn describe(self) -> String {
        let mut out = String::new();
        let mut current = Styles::new();
        let mut pending_blank = false;
        let mut in_code_block = false;
        for item in self.items {
            match item {
                Item::Tag(tag) => {
                    pending_blank = false;
                    current = Styles::new();
                    in_code_block = match tag.as_str() {
                        t if t.starts_with("pre") => true,
                        "/pre" => false,
                        _ => in_code_block,
                    };
                    out.push_str(&format!("\n<{tag}>"));
                }
                Item::Char(c, _) if in_code_block => out.push(c),
                Item::Char(c, _) if c == ' ' || c == '\n' || c == '\t' => pending_blank = true,
                Item::Char(c, styles) => {
                    if pending_blank && !out.ends_with('>') && !out.is_empty() {
                        out.push(' ');
                    }
                    pending_blank = false;
                    if styles != current {
                        out.push_str(&format!(
                            "{{{}}}",
                            styles.iter().cloned().collect::<Vec<_>>().join(",")
                        ));
                        current = styles;
                    }
                    out.push(c);
                }
            }
        }
        out.trim().to_string()
    }
}

/// What the spec expects.
pub fn expected(html: &str) -> String {
    let html = footnotes_as_pinkha_tells_them(html);
    let mut shape = Shape::default();
    let mut open: Vec<String> = Vec::new();
    let mut rest = html.as_str();
    while let Some(c) = rest.chars().next() {
        let styles: Styles = open.iter().cloned().collect();
        if c == '<'
            && let Some(end) = rest.find('>')
        {
            let tag = &rest[1..end];
            rest = &rest[end + 1..];
            html_tag(tag, &mut open, &mut shape, &styles);
            // `<pre><code>`: one thing here.
            if tag == "pre"
                && let Some(code_end) = rest.find('>')
            {
                let language = rest[..code_end]
                    .split_once("language-")
                    .map(|(_, l)| decode(l.trim_end_matches('"')))
                    .unwrap_or_default();
                shape.tag(format!("pre {language}").trim_end());
                rest = &rest[code_end + 1..];
                let close = rest.find("</code></pre>").unwrap_or(rest.len());
                let code = decode(&rest[..close]);
                shape.text(code.strip_suffix('\n').unwrap_or(&code), &Styles::new());
                shape.tag("/pre");
                rest = rest
                    .get(close + "</code></pre>".len()..)
                    .unwrap_or_default();
            }
            continue;
        }
        let first = c.len_utf8();
        let end = rest[first..].find('<').map_or(rest.len(), |i| i + first);
        shape.text(&decode(&rest[..end]), &styles);
        rest = &rest[end..];
    }
    shape.describe()
}

/// GFM numbers its footnotes and gathers them at the end, with links back.
/// Here a mark is its label, and the notes follow in the order of theirs.
fn footnotes_as_pinkha_tells_them(html: &str) -> String {
    const MARK: &str = "<sup class=\"footnote-ref\"><a href=\"#fn-";
    let (text, notes) = html
        .split_once("<section class=\"footnotes\"")
        .unwrap_or((html, ""));
    let mut out = String::new();
    for (k, part) in text.split(MARK).enumerate() {
        match part.split_once('"') {
            Some((label, rest)) if k > 0 => {
                let after = rest.split_once("</sup>").map_or("", |(_, after)| after);
                let label = percent_decode(label);
                let shown = label.replace('<', "&lt;").replace('>', "&gt;");
                let named = shown.replace('"', "&quot;");
                out.push_str(&format!("<note name=\"{named}\">{shown}</note>{after}"));
            }
            _ => out.push_str(part),
        }
    }
    let mut notes: Vec<(String, &str)> = notes
        .split("<li id=\"fn-")
        .skip(1)
        .filter_map(|note| note.split_once("\">"))
        .map(|(label, body)| {
            let body = body
                .split_once("<a href=\"#fnref-")
                .map_or(body, |(b, _)| b);
            (percent_decode(label).to_lowercase(), body)
        })
        .collect();
    notes.sort();
    for (_, body) in notes {
        out.push_str(&format!("<footnote>{body}</footnote>"));
    }
    out
}

fn percent_decode(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        let code = (byte == b'%')
            .then(|| text_of(after.get(..2)?))
            .flatten()
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        bytes.push(code.unwrap_or(byte));
        rest = if code.is_some() { &after[2..] } else { after };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn text_of(bytes: &[u8]) -> Option<&str> {
    std::str::from_utf8(bytes).ok()
}

fn html_tag(tag: &str, open: &mut Vec<String>, shape: &mut Shape, styles: &Styles) {
    let name = tag
        .trim_start_matches('/')
        .split([' ', '/'])
        .next()
        .unwrap_or_default();
    let attribute = |wanted: &str| {
        tag.split_once(&format!("{wanted}=\""))
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(value, _)| decode(value))
    };
    let style = match name {
        "em" => Some("em".to_string()),
        "strong" => Some("strong".to_string()),
        "del" => Some("del".to_string()),
        "code" => Some("code".to_string()),
        "note" => Some(format!("note {}", attribute("name").unwrap_or_default())),
        "a" => Some(link(
            &attribute("href").unwrap_or_default(),
            attribute("title").as_deref(),
        )),
        _ => None,
    };
    match style {
        Some(_) if tag.starts_with('/') => {
            open.pop();
        }
        Some(style) => open.push(style),
        None => match name {
            "p" | "thead" | "tbody" => shape.text(" ", &Styles::new()),
            "br" => shape.text("\n", styles),
            "pre" => {}
            "img" => {
                let source = attribute("src").unwrap_or_default();
                let mut styles = styles.clone();
                styles.insert(image(&source, attribute("title").as_deref()));
                shape.text(&attribute("alt").unwrap_or_default(), &styles);
            }
            "input" => shape.text(
                if tag.contains("checked") {
                    "☑ "
                } else {
                    "☐ "
                },
                &Styles::new(),
            ),
            "ol" => shape.tag(match attribute("start") {
                Some(start) => format!("ol {start}"),
                None => tag.to_string(),
            }),
            "th" | "td" => shape.tag(match attribute("align") {
                Some(align) => format!("{name} {align}"),
                None => tag.to_string(),
            }),
            "hr" => shape.tag("hr"),
            _ => shape.tag(tag),
        },
    }
}

fn link(destination: &str, title: Option<&str>) -> String {
    format!("a {}{}", encode_url(destination), title_suffix(title))
}

fn image(source: &str, title: Option<&str>) -> String {
    format!("img {}{}", encode_url(source), title_suffix(title))
}

fn title_suffix(title: Option<&str>) -> String {
    title.map_or_else(String::new, |t| format!(" \"{t}\""))
}

/// The spec's HTML percent-encodes a destination; the model keeps it as typed.
fn encode_url(url: &str) -> String {
    url.bytes()
        .map(|b| match b {
            b'\\' | b'[' | b']' | b'"' | b' ' | b'`' | 0x80.. => format!("%{b:02X}"),
            _ => char::from(b).to_string(),
        })
        .collect()
}

fn decode(html: &str) -> String {
    html.replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// What Pinkha read.
pub fn read_shape(blocks: &[Block]) -> String {
    let mut shape = Shape::default();
    siblings(blocks, &mut shape);
    let mut notes: Vec<_> = blocks
        .iter()
        .filter_map(|block| match &block.content {
            BlockContent::Footnote { label, text } => Some((label.to_lowercase(), text, block)),
            _ => None,
        })
        .collect();
    notes.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, text, block) in notes {
        shape.tag("footnote");
        inline(text, &mut shape);
        shape.text(" ", &Styles::new());
        siblings(&block.children, &mut shape);
        shape.tag("/footnote");
    }
    shape.describe()
}

fn siblings(blocks: &[Block], shape: &mut Shape) {
    let mut list: Option<&str> = None;
    for (block, number) in blocks.iter().zip(list_numbers(blocks)) {
        let wanted = match &block.content {
            BlockContent::BulletedListItem(_) | BlockContent::Todo { .. } => Some("ul"),
            BlockContent::NumberedListItem(_) => Some("ol"),
            _ => None,
        };
        let restarts = wanted == Some("ol") && block.list_start.is_some();
        if list != wanted || restarts {
            if let Some(open) = list {
                shape.tag(format!("/{open}"));
            }
            match wanted {
                Some("ol") if number != 1 => shape.tag(format!("ol {number}")),
                Some(open) => shape.tag(open),
                None => {}
            }
            list = wanted;
        }
        one(block, shape);
    }
    if let Some(open) = list {
        shape.tag(format!("/{open}"));
    }
}

fn one(block: &Block, shape: &mut Shape) {
    let plain = Styles::new();
    match &block.content {
        BlockContent::Text(runs) => inline(runs, shape),
        BlockContent::Heading { text, level } => {
            shape.tag(format!("h{level}"));
            inline(text, shape);
            shape.tag(format!("/h{level}"));
        }
        BlockContent::Quote { text, .. } => {
            shape.tag("blockquote");
            inline(text, shape);
            shape.text(" ", &plain);
            siblings(&block.children, shape);
            shape.tag("/blockquote");
            return;
        }
        BlockContent::Divider => shape.tag("hr"),
        // Told after the text: `read_shape`.
        BlockContent::Footnote { .. } => return,
        BlockContent::Raw { markdown } if is_definitions(markdown) => return,
        BlockContent::Todo { text, done } => {
            shape.tag("li");
            shape.text(if *done { "☑ " } else { "☐ " }, &plain);
            inline(text, shape);
            shape.text(" ", &plain);
            siblings(&block.children, shape);
            shape.tag("/li");
            return;
        }
        BlockContent::BulletedListItem(text) | BlockContent::NumberedListItem(text) => {
            shape.tag("li");
            inline(text, shape);
            shape.text(" ", &plain);
            siblings(&block.children, shape);
            shape.tag("/li");
            return;
        }
        BlockContent::Code { language, text } => {
            // The spec's class is the first word of the info string.
            let language = language.split([' ', '\t']).next().unwrap_or_default();
            shape.tag(format!("pre {language}").trim_end());
            shape.text(text, &plain);
            shape.tag("/pre");
        }
        BlockContent::Embed { url } => {
            shape.text(url, &[link(url, None)].into());
        }
        BlockContent::Image { file, caption, .. } => {
            let mut description = Shape::default();
            inline(caption, &mut description);
            for item in description.items {
                if let Item::Char(c, _) = item {
                    shape.text(&c.to_string(), &[image(file, None)].into());
                }
            }
        }
        BlockContent::Table(table) => {
            shape.tag("table");
            for (r, row) in table.rows().iter().enumerate() {
                shape.tag("tr");
                for (cell, alignment) in row.iter().zip(table.alignments()) {
                    let tag = if r == 0 { "th" } else { "td" };
                    let align = match alignment {
                        ColumnAlignment::Natural => "",
                        ColumnAlignment::Left => " left",
                        ColumnAlignment::Center => " center",
                        ColumnAlignment::Right => " right",
                    };
                    shape.tag(format!("{tag}{align}"));
                    inline(cell, shape);
                    shape.tag(format!("/{tag}"));
                }
                shape.tag("/tr");
            }
            shape.tag("/table");
        }
        other => shape.tag(format!("{other:?}")),
    }
    shape.text(" ", &plain);
    siblings(&block.children, shape);
}

fn inline(runs: &[InlineText], shape: &mut Shape) {
    for run in runs {
        let mut styles = Styles::new();
        for style in &run.styles {
            let title = run.styles.iter().find_map(|s| match s {
                InlineStyle::Title(title) => Some(title.as_str()),
                _ => None,
            });
            styles.insert(match style {
                InlineStyle::Footnote(label) => format!("note {label}"),
                InlineStyle::Highlight(name) => format!("mark {name}"),
                InlineStyle::Title(_) => continue,
                InlineStyle::Image(url) => image(url, title),
                InlineStyle::Bold => "strong".to_string(),
                InlineStyle::Italic => "em".to_string(),
                InlineStyle::Strikethrough => "del".to_string(),
                InlineStyle::Underline => "u".to_string(),
                InlineStyle::Link(url) => link(url, title),
                InlineStyle::Color(name) => format!("color {name}"),
                InlineStyle::Code => "code".to_string(),
                InlineStyle::Math => "math".to_string(),
                InlineStyle::Comment => "comment".to_string(),
                InlineStyle::Note => "inline note".to_string(),
                InlineStyle::Raw => "raw".to_string(),
            });
        }
        shape.text(&run.content, &styles);
    }
}
