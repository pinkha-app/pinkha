//! Markdown to blocks (`VAULT-FORMAT.md` §§ 6, 8).
//!
//! A line-based scanner. Each recognised form is read **strictly** — the
//! exact shape the writer produces, plus the common spellings Obsidian
//! writes — and anything else becomes a raw block that keeps its lines.
//! Containers (quotes, list items, `pinkha:children`) strip their prefix and
//! read their inside with the same scanner.

use std::borrow::Cow;
use std::collections::HashMap;

use uuid::Uuid;

use std::num::NonZeroU32;

use crate::domain::aside;
use crate::domain::callout::CalloutFold;
use crate::domain::leaf::{Block, BlockContent, ImageWidth, InlineText, is_web_address};
use crate::domain::math;
use crate::domain::place::percent_decode;
use crate::domain::task;
use crate::domain::verse::SITE_PASSAGE_ROOT;
use crate::domain::video::is_video;

use super::block_write::{CHILDREN_CLOSE, VERSE_LINK_TEXT, is_autolink};
use super::ids::{block_id_for_path, block_id_for_reference, is_block_reference};
use super::inline_parse::{
    Definitions, definition_at, formula_end, is_footnote_label, lone_image, opens_formula,
    parse_inline_in, resolve_wikilink, unescape,
};
use super::markers::{Marker, looks_like_marker, parse_marker, split_trailing_block_marker};
use super::tables::{starts_table, table_at};
use super::{ASSETS_DIR, BLANKS, SeenLink, VaultLinks, colors};

/// A body read: its top-level blocks with their exact source.
pub(crate) struct ParsedBody {
    pub lead: String,
    pub blocks: Vec<TopBlock>,
    pub trailer: String,
    pub refs: HashMap<Uuid, String>,
}

pub(crate) struct TopBlock {
    pub block: Block,
    pub gap: String,
    pub source: String,
    pub links: Vec<SeenLink>,
}

/// A block before ids are given.
struct Node {
    content: BlockContent,
    children: Vec<Node>,
    attributes: Option<Marker>,
    reference: Option<String>,
    first: usize,
    last: usize,
    links: Vec<SeenLink>,
    /// List items carry their children themselves; so do quotes.
    holds_children: bool,
    /// It ends in a paragraph that the next line could still go on with.
    is_open: bool,
    /// For a numbered item, its delimiter (`.` or `)`) and its number.
    number: Option<(char, u32)>,
    list_start: Option<u32>,
    /// What is in the box of a task.
    task_state: Option<char>,
}

impl Node {
    fn new(content: BlockContent, first: usize, last: usize) -> Self {
        let holds_children = matches!(
            content,
            BlockContent::BulletedListItem(_)
                | BlockContent::NumberedListItem(_)
                | BlockContent::Todo { .. }
                | BlockContent::Quote { .. }
                | BlockContent::Callout { .. }
                | BlockContent::Footnote { .. }
        );
        Self {
            content,
            children: Vec::new(),
            attributes: None,
            reference: None,
            first,
            last,
            links: Vec::new(),
            holds_children,
            is_open: false,
            number: None,
            list_start: None,
            task_state: None,
        }
    }

    fn raw(lines: &[&str], first: usize, last: usize) -> Self {
        Self::new(
            BlockContent::Raw {
                markdown: lines[first..=last].join("\n"),
            },
            first,
            last,
        )
    }
}

pub(crate) fn parse_body(body: &str, leaf_id: Uuid, links: &dyn VaultLinks) -> ParsedBody {
    // Line spans: (start, end without the newline).
    let mut spans = Vec::new();
    let mut start = 0;
    for (i, byte) in body.bytes().enumerate() {
        if byte == b'\n' {
            spans.push((start, i));
            start = i + 1;
        }
    }
    if start < body.len() {
        spans.push((start, body.len()));
    }
    let lines: Vec<&str> = spans
        .iter()
        .map(|&(s, e)| body[s..e].strip_suffix('\r').unwrap_or(&body[s..e]))
        .collect();
    let definitions = Definitions::of(&lines);
    let nodes = Scanner {
        links,
        definitions: &definitions,
    }
    .blocks(&lines);

    let mut refs = HashMap::new();
    let mut blocks = Vec::with_capacity(nodes.len());
    let mut previous_end: Option<usize> = None;
    let lead_end = nodes.first().map_or(body.len(), |n| spans[n.first].0);
    let trailer_start = nodes.last().map_or(body.len(), |n| spans[n.last].1);
    for (index, node) in nodes.into_iter().enumerate() {
        let start = spans[node.first].0;
        let end = spans[node.last].1;
        let gap = previous_end.map_or_else(String::new, |p| body[p..start].to_string());
        previous_end = Some(end);
        let mut links = Vec::new();
        collect_links(&node, &mut links);
        let block = into_block(node, leaf_id, &[index], &mut refs);
        blocks.push(TopBlock {
            block,
            gap,
            source: body[start..end].to_string(),
            links,
        });
    }
    ParsedBody {
        lead: body[..lead_end].to_string(),
        blocks,
        trailer: body[trailer_start..].to_string(),
        refs,
    }
}

fn collect_links(node: &Node, out: &mut Vec<SeenLink>) {
    out.extend(node.links.iter().cloned());
    for child in &node.children {
        collect_links(child, out);
    }
}

fn into_block(
    node: Node,
    leaf_id: Uuid,
    path: &[usize],
    refs: &mut HashMap<Uuid, String>,
) -> Block {
    let id = match &node.reference {
        Some(reference) => block_id_for_reference(leaf_id, reference),
        None => block_id_for_path(leaf_id, path),
    };
    if let Some(reference) = node.reference {
        refs.insert(id, reference);
    }
    let attribute = |name: &str| {
        node.attributes
            .as_ref()
            .and_then(|m| m.attribute(name))
            .map(str::to_string)
    };
    let color = attribute("color").map(|c| colors::canonical(&c));
    let background = attribute("background").map(|c| colors::canonical(&c));
    let direction = attribute("dir");
    let children = node
        .children
        .into_iter()
        .enumerate()
        .map(|(i, child)| {
            let mut child_path = path.to_vec();
            child_path.push(i);
            into_block(child, leaf_id, &child_path, refs)
        })
        .collect();
    let mut block = Block {
        id,
        content: node.content,
        children,
        color,
        background_color: background,
        text_direction: direction,
        list_start: node.list_start,
        task_mark: None,
    };
    if let Some(state) = node.task_state {
        block.set_task_state(state);
    }
    block
}

struct Scanner<'a> {
    links: &'a dyn VaultLinks,
    definitions: &'a Definitions,
}

fn is_blank(line: &str) -> bool {
    line.trim_matches(BLANKS).is_empty()
}

/// Up to three spaces of indentation, as CommonMark allows.
fn unindent(line: &str) -> Option<&str> {
    let spaces = line.chars().take_while(|&c| c == ' ').count();
    (spaces <= 3).then(|| &line[spaces..])
}

/// The columns of blank before the text of a line, tabs reaching the next
/// multiple of four.
fn indentation(line: &str) -> usize {
    line.chars()
        .take_while(|c| BLANKS.contains(c))
        .fold(0, |column, c| {
            if c == '\t' {
                column / 4 * 4 + 4
            } else {
                column + 1
            }
        })
}

/// A line without its first `columns` columns of blank. A tab cut in two
/// leaves the spaces it still stands for.
fn strip_columns(line: &str, columns: usize) -> Cow<'_, str> {
    let mut column = 0;
    for (at, c) in line.char_indices() {
        if column >= columns || !BLANKS.contains(&c) {
            return Cow::Borrowed(&line[at..]);
        }
        let next = if c == '\t' {
            column / 4 * 4 + 4
        } else {
            column + 1
        };
        if next > columns {
            return Cow::Owned(" ".repeat(next - columns) + &line[at + 1..]);
        }
        column = next;
    }
    Cow::Borrowed("")
}

fn is_indented_code(line: &str) -> bool {
    !is_blank(line) && indentation(line) >= 4
}

fn standalone_reference(line: &str) -> Option<String> {
    let reference = line.trim_matches(BLANKS).strip_prefix('^')?;
    is_block_reference(reference).then(|| reference.to_string())
}

fn fence_open(line: &str) -> Option<(char, usize, String)> {
    let line = unindent(line)?;
    let fence_char = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let len = line.chars().take_while(|&c| c == fence_char).count();
    if len < 3 {
        return None;
    }
    let info = line[len..].trim_matches(BLANKS);
    if fence_char == '`' && info.contains('`') {
        return None;
    }
    Some((fence_char, len, info.to_string()))
}

fn fence_closes(line: &str, fence_char: char, len: usize) -> bool {
    unindent(line).is_some_and(|l| {
        let run = l.chars().take_while(|&c| c == fence_char).count();
        run >= len && l[run..].trim_matches(BLANKS).is_empty()
    })
}

fn atx_heading(line: &str) -> Option<(u8, &str)> {
    let line = unindent(line)?;
    let level = line.chars().take_while(|&c| c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &line[level..];
    if !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    u8::try_from(level).ok().map(|l| (l, rest))
}

fn is_thematic_break(line: &str) -> bool {
    let Some(line) = unindent(line) else {
        return false;
    };
    let Some(first) = line.chars().next().filter(|c| matches!(c, '-' | '*' | '_')) else {
        return false;
    };
    let marks = line.chars().filter(|&c| c == first).count();
    marks >= 3 && line.chars().all(|c| c == first || c == ' ' || c == '\t')
}

fn is_setext_underline(line: &str) -> bool {
    unindent(line).is_some_and(|l| {
        let l = l.trim_end_matches(BLANKS);
        !l.is_empty() && (l.chars().all(|c| c == '=') || l.chars().all(|c| c == '-'))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Bullet,
    Ordered { first: bool },
}

/// A list item's marker and the text after it.
fn list_marker(line: &str) -> Option<(ListKind, &str)> {
    let line = unindent(line)?;
    let first = line.chars().next()?;
    let (kind, marker_len) = if matches!(first, '-' | '*' | '+') {
        (ListKind::Bullet, 1)
    } else {
        let digits = line.chars().take_while(char::is_ascii_digit).count();
        if !(1..=9).contains(&digits) || !line[digits..].starts_with(['.', ')']) {
            return None;
        }
        let first = line[..digits].parse::<u64>().ok() == Some(1);
        (ListKind::Ordered { first }, digits + 1)
    };
    let rest = &line[marker_len..];
    if rest.is_empty() {
        return Some((kind, ""));
    }
    let content = rest.strip_prefix([' ', '\t'])?;
    Some((kind, content))
}

/// A list item's first line, taken apart.
struct ItemStart<'a> {
    kind: ListKind,
    number: Option<(char, u32)>,
    /// The column its content starts at: what a line needs to be inside it.
    offset: usize,
    content: Cow<'a, str>,
}

fn item_start(line: &str) -> Option<ItemStart<'_>> {
    let (kind, _) = list_marker(line)?;
    let indent = indentation(line);
    let text = line.trim_start_matches(BLANKS);
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    let marker_len = digits + 1;
    let number = (digits > 0).then(|| {
        let delimiter = text[digits..].chars().next().unwrap_or('.');
        (delimiter, text[..digits].parse().unwrap_or(1))
    });
    let marker_end = indent + marker_len;
    let rest = &text[marker_len..];
    // The blanks after the marker, measured from where they stand.
    let aligned = " ".repeat(marker_end % 4) + rest;
    let gap = indentation(&aligned) - marker_end % 4;
    // Five columns or more: one belongs to the marker, the others to a block
    // of code. No text at all: the content starts one column on.
    let taken = if is_blank(rest) || gap > 4 { 1 } else { gap };
    let content = strip_columns(&aligned, marker_end % 4 + taken).into_owned();
    Some(ItemStart {
        kind,
        number,
        offset: marker_end + taken,
        content: Cow::Owned(content),
    })
}

fn is_quote(line: &str) -> bool {
    unindent(line).is_some_and(|l| l.starts_with('>'))
}

fn strip_quote(line: &str) -> &str {
    let line = unindent(line).unwrap_or(line);
    let rest = line.strip_prefix('>').unwrap_or(line);
    rest.strip_prefix(' ').unwrap_or(rest)
}

/// A line that starts a block wherever it stands: what a paragraph written
/// over several lines cannot go on with, once it has left its container.
fn starts_block(lines: &[&str], at: usize) -> bool {
    let line = lines[at];
    interrupts_paragraph(line)
        || list_marker(line).is_some()
        || looks_like_marker(line)
        || starts_table(lines, at)
        || starts_comment(lines, at)
}

/// Whether `%%` opens a comment at this line, and does not end one that the
/// text above it opened.
fn starts_comment(lines: &[&str], at: usize) -> bool {
    aside::opens_comment(lines[at])
        && lines[..at]
            .iter()
            .rev()
            .take_while(|line| !is_blank(line))
            .map(|line| line.matches("%%").count())
            .sum::<usize>()
            .is_multiple_of(2)
}

/// What opens a block on the very line of a list marker or of a quote,
/// instead of the text of the item or the quote.
fn opens_inner_block(lines: &[&str]) -> bool {
    lines.first().is_some_and(|line| {
        atx_heading(line).is_some()
            || fence_open(line).is_some()
            || is_quote(line)
            || is_thematic_break(line)
            || list_marker(line).is_some()
            || is_html_block_start(line)
            || is_indented_code(line)
            || footnote_definition(line).is_some()
            || opens_formula(line)
            || aside::opens_comment(line)
            || starts_table(lines, 0)
            || definition_at(lines, 0).is_some()
    })
}

const HTML_BLOCK_TAGS: [&str; 64] = [
    "address",
    "article",
    "aside",
    "base",
    "basefont",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hr",
    "html",
    "iframe",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "menuitem",
    "nav",
    "noframes",
    "ol",
    "optgroup",
    "option",
    "p",
    "param",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
    "script",
    "style",
];

fn is_html_block_start(line: &str) -> bool {
    let Some(line) = unindent(line) else {
        return false;
    };
    let Some(rest) = line.strip_prefix('<') else {
        return false;
    };
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let name: String = rest
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    let after = &rest[name.len()..];
    (HTML_BLOCK_TAGS.contains(&name.as_str()) || name == "pre" || name == "textarea")
        && (after.is_empty() || after.starts_with([' ', '\t', '>']) || after.starts_with("/>"))
}

/// A line that ends a paragraph by starting another block.
fn interrupts_paragraph(line: &str) -> bool {
    let trimmed = line.trim_start_matches(BLANKS);
    atx_heading(line).is_some()
        || fence_open(line).is_some()
        || is_quote(line)
        || is_thematic_break(line)
        || matches!(list_marker(line), Some((ListKind::Bullet | ListKind::Ordered { first: true }, rest)) if !rest.trim_matches(BLANKS).is_empty())
        || footnote_definition(line).is_some()
        || trimmed.starts_with("<!--")
        || opens_formula(line)
        || is_html_block_start(line)
}

/// Splits a trailing ` ^id` off a line (or a line that is only `^id`).
fn split_reference(line: &str) -> (&str, Option<String>) {
    let trimmed = line.trim_end_matches(BLANKS);
    if let Some(reference) = standalone_reference(trimmed) {
        return ("", Some(reference));
    }
    if let Some(space) = trimmed.rfind([' ', '\t'])
        && let Some(reference) = trimmed[space + 1..].strip_prefix('^')
        && is_block_reference(reference)
    {
        return (&trimmed[..space], Some(reference.to_string()));
    }
    (line, None)
}

/// The text of a paragraph's lines: edges trimmed as Markdown does, a line
/// that is only `<br>` standing for an empty line.
fn paragraph_text(lines: &[&str]) -> String {
    lines
        .iter()
        .map(|line| {
            let line = line.trim_matches([' ', '\t']);
            if line.eq_ignore_ascii_case("<br>") {
                ""
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn image_extension(path: &str) -> bool {
    let extension = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    matches!(
        extension.as_deref(),
        Some(
            "png"
                | "jpg"
                | "jpeg"
                | "gif"
                | "webp"
                | "avif"
                | "bmp"
                | "svg"
                | "heic"
                | "heif"
                | "tif"
                | "tiff"
        )
    )
}

/// The file of an image block: a name in the assets folder, a path in the
/// vault, or the address of a picture on the web.
fn picture_file(address: &str) -> String {
    if is_web_address(address) {
        return address.to_string();
    }
    let path = percent_decode(address);
    match path.strip_prefix(&format!("{ASSETS_DIR}/")) {
        Some(name) if !name.contains('/') && image_extension(name) => name.to_string(),
        _ => path,
    }
}

pub(crate) fn is_icon(title: &str) -> bool {
    if let Some(symbol) = title.strip_prefix("sf:") {
        return !symbol.is_empty() && !symbol.contains(char::is_whitespace);
    }
    !title.is_empty()
        && !title.is_ascii()
        && !title
            .chars()
            .any(|c| c.is_whitespace() || c.is_alphabetic())
}

impl Scanner<'_> {
    fn inline(&self, text: &str, links: &mut Vec<SeenLink>) -> Vec<InlineText> {
        parse_inline_in(text, self.links, self.definitions, links)
    }

    fn blocks(&self, lines: &[&str]) -> Vec<Node> {
        let mut nodes: Vec<Node> = Vec::new();
        let mut i = 0;
        let n = lines.len();
        while i < n {
            if is_blank(lines[i]) {
                i += 1;
                continue;
            }
            // `^id` alone, after a block that has none: that block's id (§ 8.3).
            if let Some(reference) = standalone_reference(lines[i])
                && (i + 1 >= n || is_blank(lines[i + 1]))
                && let Some(previous) = nodes.last_mut()
                && previous.reference.is_none()
            {
                previous.reference = Some(reference);
                previous.last = i;
                i += 1;
                continue;
            }
            if lines[i].trim_matches(BLANKS) == "<!-- pinkha:children -->"
                && let Some(previous) = nodes.last_mut()
                && !previous.holds_children
                && previous.children.is_empty()
                && let Some(close) = matching_children_end(lines, i)
            {
                previous.children = self.blocks(&lines[i + 1..close]);
                previous.last = close;
                i = close + 1;
                continue;
            }
            let start = i;
            let mut attributes = None;
            if let Some(marker) = parse_marker(lines[i]).filter(|m| m.directive == "block")
                && i + 1 < n
                && !is_blank(lines[i + 1])
                && !starts_no_block(lines[i + 1])
            {
                attributes = Some(marker);
                i += 1;
            }
            let (mut node, next) = self.block(lines, i);
            if attributes.is_some() {
                node.attributes = attributes;
                node.first = start;
            }
            if let Some((delimiter, number)) = node.number {
                let before = nodes.last().and_then(|previous| previous.number);
                // Another delimiter is another list, as CommonMark has it.
                node.list_start = match before {
                    Some((same, _)) if same == delimiter => None,
                    None if number == 1 => None,
                    _ => Some(number),
                };
            }
            nodes.push(node);
            i = next;
        }
        nodes
    }

    /// One block starting at `i`; the index after it.
    fn block(&self, lines: &[&str], i: usize) -> (Node, usize) {
        let line = lines[i];
        let trimmed = line.trim_matches(BLANKS);
        if looks_like_marker(line) {
            return (self.marker_block(lines, i), i + 1);
        }
        if trimmed.starts_with("<!--") {
            let end = (i..lines.len())
                .find(|&k| lines[k].contains("-->") && (k > i || trimmed.len() > 4))
                .unwrap_or(lines.len() - 1);
            return (Node::raw(lines, i, end), end + 1);
        }
        if let Some((fence_char, len, info)) = fence_open(line) {
            return self.code(lines, i, fence_char, len, info);
        }
        if let Some((level, rest)) = atx_heading(line) {
            let (text, reference) = split_reference(rest);
            let text = text.trim_matches(BLANKS);
            let text = trim_closing_hashes(text);
            let mut links = Vec::new();
            let mut node = Node::new(
                BlockContent::Heading {
                    text: self.inline(text, &mut links),
                    level,
                },
                i,
                i,
            );
            node.reference = reference;
            node.links = links;
            return (node, i + 1);
        }
        if is_thematic_break(line) {
            return (Node::new(BlockContent::Divider, i, i), i + 1);
        }
        if is_quote(line) {
            return self.quote(lines, i);
        }
        if opens_formula(line)
            && let Some((tex, end)) = formula(lines, i)
        {
            return (Node::new(BlockContent::Math { tex }, i, end), end + 1);
        }
        if aside::opens_comment(line)
            && let Some(opened) = trimmed.strip_prefix("%%")
        {
            let end = aside::comment_end(lines, i);
            return match comment(opened, &lines[i + 1..=end]) {
                Some(text) => (Node::new(BlockContent::Comment { text }, i, end), end + 1),
                None => (Node::raw(lines, i, end), end + 1),
            };
        }
        if let Some((source, next)) = table_at(lines, i, |line| {
            interrupts_paragraph(line) || aside::opens_comment(line)
        }) {
            let mut links = Vec::new();
            let table = source.read(|cell| self.inline(cell, &mut links));
            let mut node = Node::new(BlockContent::Table(table), i, next - 1);
            node.links = links;
            return (node, next);
        }
        if let Some((label, content)) = footnote_definition(line) {
            return self.footnote(lines, i, label, content);
        }
        if is_html_block_start(line) {
            let end = (i..lines.len())
                .take_while(|&k| !is_blank(lines[k]))
                .last()
                .unwrap_or(i);
            return (Node::raw(lines, i, end), end + 1);
        }
        if is_indented_code(line) {
            let end = (i..lines.len())
                .take_while(|&k| is_blank(lines[k]) || is_indented_code(lines[k]))
                .filter(|&k| !is_blank(lines[k]))
                .last()
                .unwrap_or(i);
            let text: Vec<Cow<str>> = lines[i..=end].iter().map(|l| strip_columns(l, 4)).collect();
            let content = BlockContent::Code {
                language: String::new(),
                text: text.join("\n"),
            };
            return (Node::new(content, i, end), end + 1);
        }
        if let Some(item) = item_start(line) {
            return self.list_item(lines, i, item);
        }
        self.paragraph(lines, i)
    }

    fn marker_block(&self, lines: &[&str], i: usize) -> Node {
        let Some(marker) = parse_marker(lines[i]) else {
            return Node::raw(lines, i, i);
        };
        let uuid = |name: &str| marker.attribute(name).and_then(|v| Uuid::parse_str(v).ok());
        let content = match marker.directive.as_str() {
            "breadcrumb" if marker.attributes.is_empty() => BlockContent::Breadcrumb,
            "leaf" => match uuid("id") {
                Some(id) => BlockContent::Leaf { id },
                None => return Node::raw(lines, i, i),
            },
            "book" => match uuid("id") {
                Some(id) => BlockContent::Book { id },
                None => return Node::raw(lines, i, i),
            },
            "embed" => match marker.attribute("url") {
                Some(url) => BlockContent::Embed {
                    url: url.to_string(),
                },
                None => return Node::raw(lines, i, i),
            },
            "pdf" => match pdf_marker(&marker) {
                Some(content) => content,
                None => return Node::raw(lines, i, i),
            },
            "video" => match video_marker(&marker) {
                Some(content) => content,
                None => return Node::raw(lines, i, i),
            },
            // A marker from a later version, or one out of place: kept as is.
            _ => return Node::raw(lines, i, i),
        };
        Node::new(content, i, i)
    }

    fn code(
        &self,
        lines: &[&str],
        i: usize,
        fence_char: char,
        len: usize,
        info: String,
    ) -> (Node, usize) {
        // Never closed: it goes on to the end, as every reader shows it.
        let close = (i + 1..lines.len()).find(|&k| fence_closes(lines[k], fence_char, len));
        let end = close.unwrap_or(lines.len());
        // An indented fence takes as much indentation off its lines.
        let indent = indentation(lines[i]);
        let text: Vec<Cow<str>> = lines[i + 1..end]
            .iter()
            .map(|line| strip_columns(line, indent.min(indentation(line))))
            .collect();
        let content = BlockContent::Code {
            language: unescape(&info),
            text: text.join("\n"),
        };
        let last = close.unwrap_or(lines.len() - 1);
        (Node::new(content, i, last), last + 1)
    }

    /// True when what is read so far ends in a paragraph that a line outside
    /// the container can still go on with (CommonMark's lazy continuation).
    fn ends_open(&self, inner: &[&str]) -> bool {
        inner.last().is_some_and(|line| !is_blank(line))
            && self
                .blocks(inner)
                .last()
                .is_some_and(|node| node.is_open && node.last + 1 == inner.len())
    }

    fn quote(&self, lines: &[&str], i: usize) -> (Node, usize) {
        let mut inner: Vec<&str> = Vec::new();
        let mut next = i;
        while next < lines.len() {
            let line = lines[next];
            if is_quote(line) {
                inner.push(strip_quote(line));
            } else if !is_blank(line) && !starts_block(lines, next) && self.ends_open(&inner) {
                inner.push(line.trim_start_matches(BLANKS));
            } else {
                break;
            }
            next += 1;
        }
        let node = self.quote_content(&inner).map_or_else(
            || Node::raw(lines, i, next - 1),
            |mut node| {
                node.first = i;
                node.last = next - 1;
                node
            },
        );
        (node, next)
    }

    fn quote_content(&self, inner: &[&str]) -> Option<Node> {
        let first = inner.first()?;
        // `[![…](…)](…)`, a linked picture, opens like a callout and is none.
        let header = first.strip_prefix("[!").filter(|h| !h.starts_with('['));
        let (icon, body) = match header {
            Some(header) => {
                let (kind, rest) = header.split_once(']')?;
                let title = rest.trim_matches(BLANKS);
                if kind.eq_ignore_ascii_case("verse") {
                    return self.verse(&inner[1..]);
                }
                // Pinkha's own: an icon in the place of the title.
                if kind != "note" || !is_icon(title) {
                    return self.callout(kind, rest, &inner[1..]);
                }
                (Some(title.to_string()), &inner[1..])
            }
            None => (None, inner),
        };
        let text_len = (0..body.len())
            .find(|&k| {
                is_blank(body[k])
                    || (k > 0
                        && (interrupts_paragraph(body[k])
                            || looks_like_marker(body[k])
                            || starts_table(body, k)))
            })
            .unwrap_or(body.len());
        let has_no_text = opens_inner_block(body)
            || body.first().is_some_and(|line| looks_like_marker(line))
            || body[..text_len]
                .iter()
                .skip(1)
                .any(|line| is_setext_underline(line));
        let text_len = if has_no_text { 0 } else { text_len };
        let mut links = Vec::new();
        let text = paragraph_text(&body[..text_len]);
        let text = if text == "&nbsp;" {
            Vec::new()
        } else {
            self.inline(&text, &mut links)
        };
        let mut node = Node::new(BlockContent::Quote { icon, text }, 0, 0);
        node.links = links;
        node.children = self.blocks(&body[text_len..]);
        node.is_open = match node.children.last() {
            Some(child) => child.is_open,
            None => text_len > 0 && text_len == body.len(),
        };
        Some(node)
    }

    /// `[!kind]`, then `+` or `-` when it folds, then its title; its blocks
    /// are the lines below.
    fn callout(&self, kind: &str, rest: &str, body: &[&str]) -> Option<Node> {
        let kind = kind.trim_matches(BLANKS);
        if kind.is_empty() {
            return None;
        }
        let (fold, title) = match rest.strip_prefix('+') {
            Some(title) => (CalloutFold::Open, title),
            None => match rest.strip_prefix('-') {
                Some(title) => (CalloutFold::Closed, title),
                None => (CalloutFold::Fixed, rest),
            },
        };
        let mut links = Vec::new();
        let content = BlockContent::Callout {
            kind: kind.to_string(),
            title: self.inline(title.trim_matches(BLANKS), &mut links),
            fold,
        };
        let mut node = Node::new(content, 0, 0);
        node.links = links;
        node.children = self.blocks(body);
        node.is_open = node.children.last().is_some_and(|child| child.is_open);
        Some(node)
    }

    fn verse(&self, body: &[&str]) -> Option<Node> {
        let last = body.iter().rev().find(|l| !is_blank(l))?;
        let destination = last
            .trim_matches(BLANKS)
            .strip_prefix(&format!("[{VERSE_LINK_TEXT}]("))?
            .strip_suffix(')')?;
        let url = match destination
            .strip_prefix('<')
            .and_then(|d| d.strip_suffix('>'))
        {
            Some(bracketed) => bracketed
                .replace("\\<", "<")
                .replace("\\>", ">")
                .replace("\\\\", "\\"),
            None => destination.to_string(),
        };
        let reference = url
            .strip_prefix(&format!("{SITE_PASSAGE_ROOT}/"))?
            .to_string();
        if reference.is_empty() {
            return None;
        }
        let passage = self.links.passage(&reference);
        Some(Node::new(BlockContent::Verse { reference, passage }, 0, 0))
    }

    /// The lines of a container that opens at `lines[i]` with `content` on its
    /// marker's line, each without its indentation; and the index after it.
    fn contained(
        &self,
        lines: &[&str],
        i: usize,
        content: String,
        offset: usize,
    ) -> (Vec<String>, usize) {
        // A tab is a level, whatever the marker's width: that is how Obsidian
        // and Pinkha indent, and taking it whole keeps the tabs of code.
        let is_inside = |l: &str| l.starts_with('\t') || indentation(l) >= offset;
        let dedent = |l: &'_ str| -> String {
            l.strip_prefix('\t')
                .map_or_else(|| strip_columns(l, offset).into_owned(), str::to_string)
        };
        let mut owned: Vec<String> = vec![content];
        let mut j = i + 1;
        while j < lines.len() {
            let line = lines[j];
            if is_blank(line) {
                let Some(k) = (j..lines.len()).find(|&k| !is_blank(lines[k])) else {
                    break;
                };
                // An item with nothing on its line holds nothing past a blank
                // one, but for the tab Pinkha writes there.
                let is_bare = owned.len() == 1 && is_blank(&owned[0]);
                if !is_inside(lines[k]) || (is_bare && !lines[k].starts_with('\t')) {
                    break;
                }
                // Blank to Markdown, but a code block may hold a line of
                // spaces: keep what follows the indent.
                owned.extend(lines[j..k].iter().map(|l| dedent(l)));
                j = k;
            } else if is_inside(line) {
                owned.push(dedent(line));
                j += 1;
            } else if !starts_block(lines, j) {
                let inner: Vec<&str> = owned.iter().map(String::as_str).collect();
                if !self.ends_open(&inner) {
                    break;
                }
                owned.push(line.trim_start_matches(BLANKS).to_string());
                j += 1;
            } else {
                break;
            }
        }
        (owned, j)
    }

    /// A footnote: its first paragraph is its text, the blocks indented by
    /// four columns below are its children.
    fn footnote(&self, lines: &[&str], i: usize, label: &str, content: &str) -> (Node, usize) {
        let content = content.trim_start_matches(BLANKS).to_string();
        let (owned, next) = self.contained(lines, i, content, 4);
        let all: Vec<&str> = owned.iter().map(String::as_str).collect();
        // `[^1]:` alone, its text on the next line.
        let body = match all.as_slice() {
            [first, second, ..] if is_blank(first) && !is_blank(second) => &all[1..],
            _ => &all[..],
        };
        let text_len = if opens_inner_block(body) {
            0
        } else {
            (1..body.len())
                .find(|&k| is_blank(body[k]) || starts_block(body, k))
                .unwrap_or(body.len())
        };
        let mut text_lines = body[..text_len].to_vec();
        let reference = text_lines.last_mut().and_then(|line| {
            let (rest, found) = split_reference(line);
            *line = rest;
            found
        });
        let mut links = Vec::new();
        let text = paragraph_text(&text_lines);
        let text = if text == "&nbsp;" {
            Vec::new()
        } else {
            self.inline(&text, &mut links)
        };
        let has_text = !text.is_empty();
        let content = BlockContent::Footnote {
            label: label.to_string(),
            text,
        };
        let mut node = Node::new(content, i, next - 1);
        node.reference = reference;
        node.links = links;
        node.children = self.blocks(&body[text_len..]);
        node.is_open = match node.children.last() {
            Some(child) => child.is_open,
            None => has_text && text_len == body.len(),
        };
        (node, next)
    }

    fn list_item(&self, lines: &[&str], i: usize, item: ItemStart<'_>) -> (Node, usize) {
        let (owned, j) = self.contained(lines, i, item.content.into_owned(), item.offset);
        let last = j - 1;
        let all: Vec<&str> = owned.iter().map(String::as_str).collect();
        // `-` alone, its content on the next line.
        let body = match all.as_slice() {
            [first, second, ..] if is_blank(first) && !is_blank(second) => &all[1..],
            _ => &all[..],
        };
        let (todo, text_first) = match item.kind {
            ListKind::Bullet => match todo_box(body[0]) {
                None => (None, body[0]),
                Some((state, rest)) => (Some(state), rest),
            },
            ListKind::Ordered { .. } => (None, body[0]),
        };
        // Any marker starts a sub-item here, an empty one or a `2.` too:
        // CommonMark reads those as text, but Pinkha has always written them
        // so, and `-` under a text would even make a heading of it.
        let text_end = (1..body.len())
            .find(|&k| is_blank(body[k]) || starts_block(body, k) || is_setext_underline(body[k]))
            .unwrap_or(body.len());
        let is_heading = body
            .get(text_end)
            .is_some_and(|line| is_setext_underline(line) && line.trim_matches(BLANKS) != "-");
        let holds_text = todo.is_some() || !(opens_inner_block(body) || is_heading);
        let text_len = if holds_text { text_end } else { 0 };
        let mut text_lines: Vec<&str> = body[..text_len].to_vec();
        if let Some(first) = text_lines.first_mut() {
            *first = text_first;
        }
        let mut reference = None;
        let mut attributes = None;
        if let Some(last_line) = text_lines.last_mut() {
            let (rest, found) = split_reference(last_line);
            reference = found;
            let (rest, marker) = strip_item_marker(rest);
            attributes = marker;
            *last_line = rest;
        }
        let mut links = Vec::new();
        let text = paragraph_text(&text_lines);
        let text = if text == "&nbsp;" {
            Vec::new()
        } else {
            self.inline(&text, &mut links)
        };
        let has_text = !text.is_empty();
        let content = match (item.kind, todo) {
            (_, Some(_)) => BlockContent::Todo { text, done: false },
            (ListKind::Bullet, None) => BlockContent::BulletedListItem(text),
            (ListKind::Ordered { .. }, None) => BlockContent::NumberedListItem(text),
        };
        let mut node = Node::new(content, i, last);
        node.reference = reference;
        node.attributes = attributes;
        node.links = links;
        node.number = item.number;
        node.task_state = todo;
        node.children = self.blocks(&body[text_len..]);
        node.is_open = match node.children.last() {
            Some(child) => child.is_open,
            None => has_text && text_len == body.len(),
        };
        (node, j)
    }

    fn paragraph(&self, lines: &[&str], i: usize) -> (Node, usize) {
        // Where reference links lead: the links that use them are read with
        // it, and nothing shows it. Kept as it is written.
        let mut after = i;
        while after < lines.len()
            && let Some((_, _, next)) = definition_at(lines, after)
        {
            after = next;
        }
        if after > i {
            return (Node::raw(lines, i, after - 1), after);
        }
        let mut end = i;
        while end + 1 < lines.len() && !is_blank(lines[end + 1]) {
            let next = lines[end + 1];
            if is_setext_underline(next) {
                // `Title` over `===`: a heading, written back as `# Title`.
                let mut links = Vec::new();
                let content = BlockContent::Heading {
                    text: self.inline(&paragraph_text(&lines[i..=end]), &mut links),
                    level: if next.contains('=') { 1 } else { 2 },
                };
                let mut node = Node::new(content, i, end + 1);
                node.links = links;
                return (node, end + 2);
            }
            if interrupts_paragraph(next)
                || looks_like_marker(next)
                || starts_table(lines, end + 1)
                || starts_comment(lines, end + 1)
            {
                break;
            }
            end += 1;
        }
        let paragraph_lines: Vec<&str> = lines[i..=end].to_vec();
        let single = paragraph_lines.len() == 1;
        let first = paragraph_lines[0].trim_matches(BLANKS);
        if let Some(inner) = first.strip_prefix("![[").and_then(|l| l.strip_suffix("]]")) {
            return (self.embed_line(lines, i, end, inner), end + 1);
        }
        if let Some(node) = self.markdown_image(lines, i, end) {
            return (node, end + 1);
        }
        if single && let Some(node) = self.single_line(first, i) {
            return (node, end + 1);
        }
        if single && standalone_reference(first).is_some() {
            // A `^id` with no block to name: kept as it is.
            return (Node::raw(lines, i, end), end + 1);
        }
        let mut text_lines = paragraph_lines;
        let mut reference = None;
        if let Some(last) = text_lines.last_mut() {
            let (rest, found) = split_reference(last);
            if found.is_some() {
                reference = found;
                *last = rest;
            }
        }
        if text_lines.len() > 1
            && text_lines
                .last()
                .is_some_and(|l| l.trim_matches(BLANKS).is_empty())
        {
            text_lines.pop();
        }
        let text = paragraph_text(&text_lines);
        let mut links = Vec::new();
        let runs = if text == "&nbsp;" {
            Vec::new()
        } else {
            self.inline(&text, &mut links)
        };
        let mut node = Node::new(BlockContent::Text(runs), i, end);
        node.is_open = true;
        node.reference = reference;
        node.links = links;
        (node, end + 1)
    }

    /// `![description|300](address)` alone in its paragraph, or with no
    /// description and its caption on the lines below: an image block.
    fn markdown_image(&self, lines: &[&str], i: usize, end: usize) -> Option<Node> {
        let (label, address) = lone_image(lines[i].trim_matches(BLANKS))?;
        if label.is_empty()
            && i == end
            && !is_web_address(&address)
            && let address = percent_decode(&address)
            && let Some(content) = pdf(&address).or_else(|| video(&address, &[]))
        {
            return Some(Node::new(content, i, end));
        }
        let (description, size) = match label.rsplit_once('|') {
            Some((before, size)) if !ends_with_escape(before) && size.parse::<u32>().is_ok() => {
                (before, size.parse().ok())
            }
            _ => (label.as_str(), None),
        };
        let mut links = Vec::new();
        let caption = match (end > i, description.is_empty()) {
            (false, _) => self.inline(description, &mut links),
            (true, true) => self.inline(&paragraph_text(&lines[i + 1..=end]), &mut links),
            // Text goes on after the picture: a paragraph that holds one.
            (true, false) => return None,
        };
        let content = BlockContent::Image {
            file: picture_file(&address),
            caption,
            width: size.map_or(ImageWidth::Full, ImageWidth::from_pixels),
        };
        let mut node = Node::new(content, i, end);
        node.links = links;
        Some(node)
    }

    /// A line alone in its paragraph that is a block of its own.
    fn single_line(&self, line: &str, i: usize) -> Option<Node> {
        if let Some(target) = line.strip_prefix("[[").and_then(|l| l.strip_suffix("]]"))
            && !target.contains(['|', '[', ']', '#', '^'])
            && let Some(leaf) = self.links.leaf_by_target(target)
            && leaf.is_subpage
        {
            let mut node = Node::new(BlockContent::Leaf { id: leaf.id }, i, i);
            node.links.push(SeenLink::SubPage {
                target: target.to_string(),
                id: leaf.id,
            });
            return Some(node);
        }
        if let Some(url) = line.strip_prefix('<').and_then(|l| l.strip_suffix('>'))
            && is_autolink(url)
        {
            return Some(Node::new(
                BlockContent::Embed {
                    url: url.to_string(),
                },
                i,
                i,
            ));
        }
        None
    }

    fn embed_line(&self, lines: &[&str], i: usize, end: usize, inner: &str) -> Node {
        let parts: Vec<&str> = inner.split('|').collect();
        let path = parts[0];
        if image_extension(path) {
            let width = match parts.as_slice() {
                [_] => ImageWidth::Full,
                [_, size] => match size.trim_matches(BLANKS).parse::<u32>() {
                    Ok(px) => ImageWidth::from_pixels(px),
                    Err(_) => return Node::raw(lines, i, end),
                },
                _ => return Node::raw(lines, i, end),
            };
            let file = match path.strip_prefix(&format!("{ASSETS_DIR}/")) {
                Some(name) if !name.contains('/') && image_extension(name) => name.to_string(),
                _ => path.to_string(),
            };
            let mut links = Vec::new();
            let caption = self.inline(&paragraph_text(&lines[i + 1..=end]), &mut links);
            let mut node = Node::new(
                BlockContent::Image {
                    file,
                    caption,
                    width,
                },
                i,
                end,
            );
            node.links = links;
            return node;
        }
        if end == i
            && let Some(content) = video(path, &parts[1..])
        {
            return Node::new(content, i, i);
        }
        if end != i || parts.len() != 1 {
            return Node::raw(lines, i, end);
        }
        if let Some(content) = pdf(path) {
            return Node::new(content, i, i);
        }
        if path.to_ascii_lowercase().ends_with(".base") {
            return match self.links.book_by_target(path) {
                Some(id) => {
                    let mut node = Node::new(BlockContent::Book { id }, i, i);
                    node.links.push(SeenLink::Book {
                        target: path.to_string(),
                        id,
                    });
                    node
                }
                None => Node::raw(lines, i, i),
            };
        }
        let mut links = Vec::new();
        match resolve_wikilink(path, self.links, &mut links) {
            Some((link, _)) => {
                let mut node = Node::new(BlockContent::Embed { url: link.url() }, i, i);
                node.links = links;
                node
            }
            None => Node::raw(lines, i, i),
        }
    }
}

/// `file.pdf#page=3&height=400`. A setting Pinkha does not know keeps the
/// line as source.
fn pdf(target: &str) -> Option<BlockContent> {
    let (path, settings) = target.split_once('#').unwrap_or((target, ""));
    if !is_pdf(path) {
        return None;
    }
    let (mut page, mut height) = (None, None);
    for setting in settings.split('&').filter(|setting| !setting.is_empty()) {
        let (name, value) = setting.split_once('=')?;
        let place = match name {
            "page" => &mut page,
            "height" => &mut height,
            _ => return None,
        };
        let value = value.parse::<NonZeroU32>().ok()?;
        if place.replace(value).is_some() {
            return None;
        }
    }
    let file = match path.strip_prefix(&format!("{ASSETS_DIR}/")) {
        Some(name) if !name.contains('/') => name,
        _ => path,
    };
    Some(BlockContent::Pdf {
        file: file.to_string(),
        page,
        height,
    })
}

/// `file.mp4`, or `file.mp4|300`. A moment (`#t=10`) keeps the line as source.
fn video(path: &str, settings: &[&str]) -> Option<BlockContent> {
    if !is_video(path) {
        return None;
    }
    let width = match settings {
        [] => ImageWidth::Full,
        [size] => ImageWidth::from_pixels(size.trim_matches(BLANKS).parse().ok()?),
        _ => return None,
    };
    let file = match path.strip_prefix(&format!("{ASSETS_DIR}/")) {
        Some(name) if !name.contains('/') => name,
        _ => path,
    };
    Some(BlockContent::Video {
        file: file.to_string(),
        width,
    })
}

fn video_marker(marker: &Marker) -> Option<BlockContent> {
    let width = match marker.attribute("width") {
        Some(pixels) => ImageWidth::from_pixels(pixels.parse().ok()?),
        None => ImageWidth::Full,
    };
    Some(BlockContent::Video {
        file: marker.attribute("file")?.to_string(),
        width,
    })
}

fn pdf_marker(marker: &Marker) -> Option<BlockContent> {
    let number = |name: &str| match marker.attribute(name) {
        Some(value) => value.parse::<NonZeroU32>().map(Some).ok(),
        None => Some(None),
    };
    Some(BlockContent::Pdf {
        file: marker.attribute("file")?.to_string(),
        page: number("page")?,
        height: number("height")?,
    })
}

pub(crate) fn is_pdf(path: &str) -> bool {
    let stem = path.len().checked_sub(4).filter(|stem| *stem > 0);
    stem.and_then(|stem| path.get(stem..))
        .is_some_and(|extension| extension.eq_ignore_ascii_case(".pdf"))
}

/// The TeX of the block whose `$$` opens `lines[at]`, and its last line. A
/// line of dollars alone adds nothing to it.
fn formula(lines: &[&str], at: usize) -> Option<(String, usize)> {
    let first = lines[at].trim_start_matches(BLANKS).strip_prefix("$$")?;
    let end = formula_end(lines, at)?;
    if end == at {
        let fence = math::block_fence(first)?;
        return Some((first[..fence].trim().to_string(), at));
    }
    let last = math::block_fence(lines[end]).map_or("", |fence| &lines[end][..fence]);
    let mut tex: Vec<&str> = Vec::new();
    tex.extend(Some(first.trim()).filter(|line| !line.is_empty()));
    tex.extend(&lines[at + 1..end]);
    tex.extend(Some(last.trim_end()).filter(|line| !line.is_empty()));
    Some((tex.join("\n"), end))
}

/// The text of a comment: what follows its `%%` on the first line, and its
/// other lines up to the closing one. `None` when a text goes on after it.
fn comment(opened: &str, others: &[&str]) -> Option<String> {
    let mut text: Vec<&str> = Vec::new();
    text.extend(Some(opened.trim()).filter(|line| !line.is_empty()));
    if let Some((last, between)) = others.split_last() {
        text.extend(between);
        match last.split_once("%%") {
            Some((_, after)) if !after.trim().is_empty() => return None,
            Some((before, _)) => {
                text.extend(Some(before.trim_end()).filter(|line| !line.is_empty()));
            }
            // Nothing ends it: all of it is hidden.
            None => text.push(last),
        }
    }
    Some(text.join("\n"))
}

/// Whether what follows `text` is escaped: an even number of backslashes is
/// only backslashes.
fn ends_with_escape(text: &str) -> bool {
    let backslashes = text.chars().rev().take_while(|c| *c == '\\').count();
    !backslashes.is_multiple_of(2)
}

/// The character in the box that opens an item, and the text after it.
fn todo_box(content: &str) -> Option<(char, &str)> {
    let mut chars = content.chars();
    let (Some('['), Some(mark), Some(']')) = (chars.next(), chars.next(), chars.next()) else {
        return None;
    };
    let after = chars.as_str();
    let rest = match after.strip_prefix([' ', '\t']) {
        Some(rest) => rest,
        None if after.is_empty() => "",
        None => return None,
    };
    let state = match mark {
        'X' => task::DONE,
        mark => mark,
    };
    (matches!(state, task::OPEN | task::DONE) || task::is_mark(state)).then_some((state, rest))
}

/// A `pinkha:block` marker at the end of an item's text, or as its whole text.
fn strip_item_marker(text: &str) -> (&str, Option<Marker>) {
    if let Some(marker) = parse_marker(text).filter(|m| m.directive == "block") {
        return ("", Some(marker));
    }
    split_trailing_block_marker(text)
}

fn trim_closing_hashes(text: &str) -> &str {
    let without = text.trim_end_matches('#');
    if without.len() == text.len() {
        return text;
    }
    if without.is_empty() {
        return "";
    }
    if without.ends_with([' ', '\t']) {
        without.trim_end_matches(BLANKS)
    } else {
        text
    }
}

/// A marker line that is not a block itself: an attribute marker cannot sit
/// on top of it.
fn starts_no_block(line: &str) -> bool {
    let trimmed = line.trim_matches(BLANKS);
    trimmed == CHILDREN_CLOSE
        || trimmed == "<!-- pinkha:/children -->"
        || parse_marker(line).is_some_and(|m| matches!(m.directive.as_str(), "block" | "children"))
}

/// The `<!-- /pinkha:children -->` that closes the one opened at `open`.
fn matching_children_end(lines: &[&str], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (k, line) in lines.iter().enumerate().skip(open) {
        match line.trim_matches(BLANKS) {
            "<!-- pinkha:children -->" => depth += 1,
            // The grammar's `pinkha:/children` spelling is read too (§ 6.6).
            CHILDREN_CLOSE | "<!-- pinkha:/children -->" => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

/// `[^label]: text`, a footnote (not `[^x](url)`, a link).
fn footnote_definition(line: &str) -> Option<(&str, &str)> {
    let (label, text) = unindent(line)?.strip_prefix("[^")?.split_once("]:")?;
    is_footnote_label(label).then_some((label, text))
}
