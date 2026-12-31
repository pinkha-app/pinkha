//! Blocks to Markdown (`VAULT-FORMAT.md` §§ 6, 8, 15–16).
//!
//! Every function here returns lines **without** their container prefix:
//! a quote adds `> ` to its children's lines, a list item a tab. The text of
//! each line is protected so that it cannot start another block (§ 6.7).

use std::collections::HashMap;

use uuid::Uuid;

use std::num::NonZeroU32;

use crate::domain::aside;
use crate::domain::callout::CalloutFold;
use crate::domain::leaf::{
    Block, BlockContent, ImageWidth, InlineStyle, InlineText, is_web_address, list_numbers,
};
use crate::domain::math;
use crate::domain::place::LeafLink;
use crate::domain::task;
use crate::domain::verse::{
    ONT_ATTRIBUTION, PassageRun, SITE_PASSAGE_ROOT, VersePassage, VerseReference,
};
use crate::domain::video::is_video;

use super::block_parse::image_extension;
use super::block_parse::is_icon;
use super::block_parse::is_pdf;
use super::inline_parse::lone_image;
use super::inline_write::{
    Style, alias_is_safe, link_destination, normalize, starts_entity, wikilink_target, write_cell,
    write_inline,
};
use super::markers::write_marker;
use super::tables::table_lines;
use super::{ASSETS_DIR, Separation, VaultLinks, colors};

pub(crate) struct Env<'a> {
    pub links: &'a dyn VaultLinks,
    pub refs: &'a HashMap<Uuid, String>,
}

/// The line that closes `<!-- pinkha:children -->` (O12-A), written like an
/// HTML closing tag, as the sample vault verified in Obsidian has it.
pub(crate) const CHILDREN_CLOSE: &str = "<!-- /pinkha:children -->";

/// The text of the link that closes a verse callout (O4-B).
pub(crate) const VERSE_LINK_TEXT: &str = "Lire sur ontbible.com";

/// How a list item is marked: its bullet, or its number and the delimiter
/// after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Mark {
    pub bullet: char,
    pub number: u32,
    pub delimiter: char,
}

impl Default for Mark {
    fn default() -> Self {
        Self {
            bullet: '-',
            number: 0,
            delimiter: '.',
        }
    }
}

impl Mark {
    /// The mark of `block`, which shows `number`. `previous` is the mark of
    /// the item before it in the same run, `typed` the one the block had in
    /// the file. A list that starts right after another one takes the other
    /// delimiter: that is what tells them apart in Markdown.
    pub(crate) fn after(
        previous: Option<Mark>,
        typed: Option<Mark>,
        block: &Block,
        number: u32,
    ) -> Self {
        let mark = previous.or(typed).unwrap_or_default();
        let splits = previous.is_some_and(|p| p.number_is_set()) && block.list_start.is_some();
        Self {
            bullet: mark.bullet,
            number,
            delimiter: match (splits, mark.delimiter) {
                (true, '.') => ')',
                (true, _) => '.',
                (false, delimiter) => delimiter,
            },
        }
    }

    fn number_is_set(self) -> bool {
        self.number != NOT_NUMBERED
    }
}

/// [`Mark::number`] of a block that has none.
pub(crate) const NOT_NUMBERED: u32 = u32::MAX;

/// One top-level block, its lines joined, no final newline.
pub(crate) fn encode_top_level(block: &Block, mark: Mark, env: &Env<'_>) -> String {
    encode_block(block, mark, env).join("\n")
}

/// The mark number of each sibling: [`list_numbers`], with no number at all
/// told apart from 0.
pub(crate) fn mark_numbers(blocks: &[Block]) -> Vec<u32> {
    list_numbers(blocks)
        .into_iter()
        .zip(blocks)
        .map(|(number, block)| match block.content {
            BlockContent::NumberedListItem(_) => number,
            _ => NOT_NUMBERED,
        })
        .collect()
}

/// Siblings, separated as § 6.1 says, numbered items counted per run.
pub(crate) fn encode_siblings(blocks: &[Block], env: &Env<'_>) -> Vec<String> {
    let mut lines = Vec::new();
    let mut previous: Option<(Separation, Mark)> = None;
    for (block, number) in blocks.iter().zip(mark_numbers(blocks)) {
        let separation = Separation::of(&block.content);
        let mark = Mark::after(
            previous
                .filter(|(before, _)| *before == separation)
                .map(|(_, mark)| mark),
            None,
            block,
            number,
        );
        if let Some((before, _)) = previous
            && Separation::between(before, separation) == "\n\n"
        {
            lines.push(String::new());
        }
        lines.extend(encode_block(block, mark, env));
        previous = Some((separation, mark));
    }
    lines
}

fn encode_block(block: &Block, mark: Mark, env: &Env<'_>) -> Vec<String> {
    let reference = env.refs.get(&block.id);
    let mut lines = Vec::new();
    let attributes = block_attributes(block);
    let is_list = is_list_item(&block.content);
    if !is_list && let Some(marker) = &attributes {
        lines.push(marker.clone());
    }
    match &block.content {
        BlockContent::Text(runs) => {
            let mut text = paragraph(runs, env);
            if text.is_empty() {
                text.push("&nbsp;".to_string());
            } else if let [only] = text.as_mut_slice() {
                keep_paragraph_apart_from_subpage(only, runs, env);
                keep_paragraph_apart_from_picture(only);
            }
            append_inline_reference(&mut text, reference);
            lines.extend(text);
        }
        BlockContent::Heading { text, level } => {
            let mut line = "#".repeat(usize::from(*level).clamp(1, 6));
            let inline = write_inline(text, env.links).replace('\n', "<br>");
            if !inline.is_empty() {
                line.push(' ');
                line.push_str(&protect_edges(&inline));
            }
            let mut text = vec![line];
            append_inline_reference(&mut text, reference);
            lines.extend(text);
        }
        BlockContent::Callout { kind, title, fold } => {
            let mark = match fold {
                CalloutFold::Fixed => "",
                CalloutFold::Open => "+",
                CalloutFold::Closed => "-",
            };
            let title = protect_edges(&write_inline(title, env.links).replace('\n', "<br>"));
            // `[!note] 💡` is a callout of Pinkha's own (N18).
            let kind = match kind.as_str() {
                "note" if is_icon(&title) => "NOTE",
                kind => kind,
            };
            let mut inner = vec![
                format!("[!{kind}]{mark} {title}")
                    .trim_end_matches([' ', '\t'])
                    .to_string(),
            ];
            inner.extend(encode_siblings(&block.children, env));
            lines.extend(quoted(inner));
            append_own_line_reference(&mut lines, reference);
            return lines;
        }
        BlockContent::Quote { icon, text } => {
            let mut inner = Vec::new();
            if let Some(icon) = icon.as_deref().filter(|i| !i.is_empty()) {
                inner.push(format!("[!note] {icon}"));
            }
            let mut body = paragraph(text, env);
            // A quote that is a list, a heading, another quote… has no text
            // of its own: its first line is theirs.
            if body.is_empty() && !block.children.first().is_some_and(opens_on_its_own) {
                body.push("&nbsp;".to_string());
            }
            let has_text = !body.is_empty();
            inner.extend(body);
            if !block.children.is_empty() {
                if has_text {
                    inner.push(String::new());
                }
                inner.extend(encode_siblings(&block.children, env));
            }
            lines.extend(quoted(inner));
            append_own_line_reference(&mut lines, reference);
            return lines;
        }
        BlockContent::Divider => lines.push("---".to_string()),
        BlockContent::Todo { text, .. } => {
            let state = block.task_state().unwrap_or(task::OPEN);
            let marker = format!("{} [{state}]", mark.bullet);
            return list_item(&marker, text, block, attributes, reference, env);
        }
        BlockContent::BulletedListItem(text) => {
            return list_item(
                &mark.bullet.to_string(),
                text,
                block,
                attributes,
                reference,
                env,
            );
        }
        BlockContent::NumberedListItem(text) => {
            let marker = format!("{}{}", mark.number, mark.delimiter);
            return list_item(&marker, text, block, attributes, reference, env);
        }
        BlockContent::Code { language, text } => lines.extend(fenced(language, text)),
        BlockContent::Breadcrumb => lines.push(write_marker("breadcrumb", &[])),
        BlockContent::Book { id } => lines.push(match env.links.book_target(*id) {
            Some(target) => format!("![[{target}]]"),
            None => write_marker("book", &[("id", &id.to_string())]),
        }),
        BlockContent::Leaf { id } => lines.push(match env.links.leaf_target(*id) {
            Some(target) if target.is_subpage => format!("[[{}]]", target.path),
            _ => write_marker("leaf", &[("id", &id.to_string())]),
        }),
        BlockContent::Embed { url } => lines.push(embed(url, env)),
        BlockContent::Pdf { file, page, height } => lines.push(pdf(file, *page, *height)),
        BlockContent::Video { file, width } => lines.push(video(file, *width)),
        BlockContent::Image {
            file,
            caption,
            width,
        } => {
            if is_web_address(file) || !can_be_embedded(file) {
                // On the web, or named as `![[…]]` cannot: Markdown's own form.
                let size = match width {
                    ImageWidth::Full => String::new(),
                    sized => format!("|{}", sized.pixels()),
                };
                // Words alone describe the picture; anything richer goes
                // under it, as for a picture of the vault.
                let is_plain = normalize(caption)
                    .iter()
                    .all(|(text, style)| *style == Style::default() && !text.contains('\n'));
                let (description, below) = if is_plain {
                    (write_inline(caption, env.links), Vec::new())
                } else {
                    (String::new(), paragraph(caption, env))
                };
                lines.push(format!("![{description}{size}]({})", bare_address(file)));
                lines.extend(below);
                append_own_line_reference(&mut lines, reference);
                return with_children(lines, block, env);
            }
            let path = if file.contains('/') {
                file.clone()
            } else {
                format!("{ASSETS_DIR}/{file}")
            };
            let size = match width {
                ImageWidth::Full => String::new(),
                sized => format!("|{}", sized.pixels()),
            };
            lines.push(format!("![[{path}{size}]]"));
            lines.extend(paragraph(caption, env));
        }
        BlockContent::Verse { reference, passage } => {
            lines.extend(quoted(verse(reference, passage.as_ref(), env)));
        }
        BlockContent::Footnote { label, text } => {
            let marker = format!("[^{label}]:");
            lines.extend(contained(&marker, "\t", text, block, None, reference, env));
            return lines;
        }
        BlockContent::Table(table) => lines.extend(table_lines(table, |cell| {
            protect_edges(&write_cell(cell, env.links).replace('\n', "<br>"))
        })),
        BlockContent::Math { tex } => {
            lines.push("$$".to_string());
            if !tex.is_empty() {
                lines.extend(math::block_source(tex).split('\n').map(str::to_string));
            }
            lines.push("$$".to_string());
        }
        BlockContent::Comment { text } => {
            lines.push("%%".to_string());
            if !text.is_empty() {
                lines.extend(aside::block_source(text).split('\n').map(str::to_string));
            }
            lines.push("%%".to_string());
        }
        BlockContent::Raw { markdown } => lines.extend(markdown.split('\n').map(str::to_string)),
    }
    let inline_reference = matches!(
        block.content,
        BlockContent::Text(_) | BlockContent::Heading { .. }
    );
    if !inline_reference {
        append_own_line_reference(&mut lines, reference);
    }
    with_children(lines, block, env)
}

fn with_children(mut lines: Vec<String>, block: &Block, env: &Env<'_>) -> Vec<String> {
    if !block.children.is_empty() {
        lines.push(String::new());
        lines.push(write_marker("children", &[]));
        lines.push(String::new());
        lines.extend(encode_siblings(&block.children, env));
        lines.push(String::new());
        lines.push(CHILDREN_CLOSE.to_string());
    }
    lines
}

/// Whether `![[file]]` reads back as this file.
fn can_be_embedded(file: &str) -> bool {
    image_extension(file) && !file.contains(['|', '[', ']', '#', '^', '\n'])
}

/// An address no `<…>` has to hold: those are for a paragraph that is only a
/// picture ([`lone_image`]).
fn bare_address(address: &str) -> String {
    let address = if is_web_address(address) {
        address.to_string()
    } else {
        address.replace('%', "%25")
    };
    address
        .chars()
        .map(|c| match c {
            ' ' | '(' | ')' | '<' | '>' | '\\' => format!("%{:02X}", u32::from(c)),
            c if c.is_control() => format!("%{:02X}", u32::from(c)),
            c => c.to_string(),
        })
        .collect::<String>()
        .replace('&', "&amp;")
}

/// `color`, `background`, `dir` — only those set (§ 6.5).
fn block_attributes(block: &Block) -> Option<String> {
    let set = |value: &Option<String>| value.clone().filter(|v| !v.is_empty());
    let color = set(&block.color).map(|c| colors::canonical(&c));
    let background = set(&block.background_color).map(|c| colors::canonical(&c));
    let direction = set(&block.text_direction);
    let mut attributes: Vec<(&str, &str)> = Vec::new();
    if let Some(color) = &color {
        attributes.push(("color", color));
    }
    if let Some(background) = &background {
        attributes.push(("background", background));
    }
    if let Some(direction) = &direction {
        attributes.push(("dir", direction));
    }
    (!attributes.is_empty()).then(|| write_marker("block", &attributes))
}

fn append_inline_reference(lines: &mut [String], reference: Option<&String>) {
    if let (Some(reference), Some(last)) = (reference, lines.last_mut()) {
        last.push_str(" ^");
        last.push_str(reference);
    }
}

/// Quotes, callouts, code and the others: `^id` on its own line, after a blank one (§ 8.3).
fn append_own_line_reference(lines: &mut Vec<String>, reference: Option<&String>) {
    if let Some(reference) = reference {
        lines.push(String::new());
        lines.push(format!("^{reference}"));
    }
}

/// A paragraph's lines, each protected; no line at all for empty text.
fn paragraph(runs: &[InlineText], env: &Env<'_>) -> Vec<String> {
    let inline = write_inline(runs, env.links);
    if inline.is_empty() {
        return Vec::new();
    }
    inline.split('\n').map(protect_line).collect()
}

/// A line inside a block: an empty line becomes `<br>` (a blank line would
/// end the block), what would start another block is escaped, and blanks at
/// the edges become entities (§ 6.7).
pub(crate) fn protect_line(line: &str) -> String {
    if line.is_empty() {
        return "<br>".to_string();
    }
    let mut out = protect_edges(line);
    // `===` under a text would make a heading of it.
    let is_underline = out.starts_with('=') && out.chars().all(|c| c == '=');
    if out.starts_with(['-', '+']) || is_underline {
        out.insert(0, '\\');
    } else {
        let digits = out.chars().take_while(char::is_ascii_digit).count();
        if (1..=9).contains(&digits) && out[digits..].starts_with(['.', ')']) {
            out.insert(digits, '\\');
        }
    }
    out
}

/// Markdown trims spaces and tabs at a line's edges: the first and the last
/// become entities.
fn protect_edges(line: &str) -> String {
    let entity = |c: char| if c == '\t' { "&#9;" } else { "&#32;" };
    let mut out = String::with_capacity(line.len() + 10);
    let chars: Vec<char> = line.chars().collect();
    let last = chars.len().saturating_sub(1);
    for (i, &c) in chars.iter().enumerate() {
        if (i == 0 || i == last) && matches!(c, ' ' | '\t') {
            out.push_str(entity(c));
        } else {
            out.push(c);
        }
    }
    out
}

/// A paragraph that is only `[[Cible]]` would read back as a sub-page block:
/// the paragraph always carries an alias (§ 6.3).
fn keep_paragraph_apart_from_subpage(line: &mut String, runs: &[InlineText], env: &Env<'_>) {
    let Some(inner) = line.strip_prefix("[[").and_then(|l| l.strip_suffix("]]")) else {
        return;
    };
    if inner.contains(['|', '[', ']']) {
        return;
    }
    let text: String = runs.iter().map(|r| r.content.as_str()).collect();
    if alias_is_safe(&text) {
        *line = format!("[[{inner}|{text}]]");
        return;
    }
    // No alias can hold this text (`]]`, `|`…): the link is written as a
    // Markdown link to the file instead, which no sub-page looks like.
    let links = NoBareWikilinks(env.links);
    *line = protect_line(&write_inline(runs, &links));
}

/// A paragraph that is only a picture would read back as an image block: its
/// address goes in `<…>`, which an image block never writes.
fn keep_paragraph_apart_from_picture(line: &mut String) {
    let Some((_, address)) = lone_image(line) else {
        return;
    };
    let written = link_destination(&address).chars().count();
    let escaped = address.matches(['[', ']', '`']).count();
    // `(address)` ends the line.
    let from_end = written + escaped + 1;
    if let Some((start, _)) = line.char_indices().rev().nth(from_end - 1) {
        line.insert(start, '<');
        line.insert(line.len() - 1, '>');
    }
}

/// The vault's links, with titles no text equals: a link to a leaf is then
/// never a bare `[[Name]]`.
struct NoBareWikilinks<'a>(&'a dyn VaultLinks);

impl VaultLinks for NoBareWikilinks<'_> {
    fn leaf_by_target(&self, target: &str) -> Option<super::LinkedLeaf> {
        self.0.leaf_by_target(target)
    }

    fn book_by_target(&self, target: &str) -> Option<Uuid> {
        self.0.book_by_target(target)
    }

    fn passage(&self, reference: &str) -> Option<VersePassage> {
        self.0.passage(reference)
    }

    fn leaf_target(&self, id: Uuid) -> Option<super::LinkTarget> {
        self.0.leaf_target(id).map(|mut target| {
            target.title = "\u{0}".to_string();
            target
        })
    }

    fn book_target(&self, id: Uuid) -> Option<String> {
        self.0.book_target(id)
    }
}

fn quoted(lines: Vec<String>) -> Vec<String> {
    lines
        .into_iter()
        .map(|line| {
            if line.is_empty() {
                ">".to_string()
            } else {
                format!("> {line}")
            }
        })
        .collect()
}

fn is_list_item(content: &BlockContent) -> bool {
    !matches!(
        Separation::of(content),
        Separation::Other | Separation::Footnote
    )
}

fn list_item(
    marker: &str,
    text: &[InlineText],
    block: &Block,
    attributes: Option<String>,
    reference: Option<&String>,
    env: &Env<'_>,
) -> Vec<String> {
    // Past the marker: a tab reaches the fourth column, and a number of three
    // digits goes further.
    let indent = match marker.split(' ').next().map_or(1, str::len) + 1 {
        ..=4 => "\t".to_string(),
        wide => " ".repeat(wide),
    };
    contained(marker, &indent, text, block, attributes, reference, env)
}

/// A block that holds others: its marker and its text, then its children,
/// indented by `indent`.
fn contained(
    marker: &str,
    indent: &str,
    text: &[InlineText],
    block: &Block,
    attributes: Option<String>,
    reference: Option<&String>,
    env: &Env<'_>,
) -> Vec<String> {
    let body = paragraph(text, env);
    let mut lines = Vec::with_capacity(body.len() + 1);
    match body.split_first() {
        Some((first, rest)) => {
            lines.push(format!("{marker} {first}"));
            lines.extend(rest.iter().map(|line| format!("\t{line}")));
        }
        // Nothing past a blank line belongs to an item whose own line is
        // empty: what only a blank line can introduce needs a line above it.
        None if block
            .children
            .first()
            .is_some_and(|c| needs_blank_line(c) && !opens_on_its_own(c)) =>
        {
            lines.push(format!("{marker} &nbsp;"));
        }
        None => lines.push(marker.to_string()),
    }
    if let Some(last) = lines.last_mut() {
        if let Some(attributes) = attributes {
            last.push(' ');
            last.push_str(&attributes);
        }
        if let Some(reference) = reference {
            last.push_str(" ^");
            last.push_str(reference);
        }
    }
    if let Some(first_child) = block.children.first() {
        // Its text, or a block marker or an id in the place of one.
        let has_text = lines.len() > 1 || lines[0] != marker;
        if needs_blank_line(first_child) && (has_text || !opens_on_its_own(first_child)) {
            lines.push(String::new());
        }
        for line in encode_siblings(&block.children, env) {
            lines.push(if line.is_empty() {
                line
            } else {
                format!("{indent}{line}")
            });
        }
    }
    lines
}

/// Whether a blank line keeps a first child apart from the text above it:
/// anything but a list item, and the items a text would swallow — an empty
/// one, or a list that starts at another number than 1.
fn needs_blank_line(first_child: &Block) -> bool {
    match &first_child.content {
        BlockContent::BulletedListItem(text) => is_blank_text(text),
        BlockContent::NumberedListItem(text) => {
            is_blank_text(text) || first_child.list_start.is_some_and(|start| start != 1)
        }
        BlockContent::Todo { .. } => false,
        _ => true,
    }
}

fn is_blank_text(runs: &[InlineText]) -> bool {
    runs.iter().all(|run| run.content.is_empty())
}

/// Whether a block standing first in a quote or an item is seen as that
/// block, and not as the text of its container.
fn opens_on_its_own(block: &Block) -> bool {
    (is_list_item(&block.content) || block_attributes(block).is_none())
        && matches!(
            block.content,
            BlockContent::Heading { .. }
                | BlockContent::Quote { .. }
                | BlockContent::Callout { .. }
                | BlockContent::Divider
                | BlockContent::Todo { .. }
                | BlockContent::BulletedListItem(_)
                | BlockContent::NumberedListItem(_)
                | BlockContent::Code { .. }
                | BlockContent::Table(_)
                | BlockContent::Math { .. }
                | BlockContent::Comment { .. }
                | BlockContent::Footnote { .. }
        )
}

/// A language as an info string, where escapes and entities are read.
fn info_string(language: &str) -> String {
    let mut out = String::new();
    for (at, c) in language.char_indices() {
        let next = language[at + c.len_utf8()..].chars().next();
        match c {
            '\\' if next.is_some_and(|n| n.is_ascii_punctuation()) => out.push_str("\\\\"),
            '&' if starts_entity(&language[at..]) => out.push_str("&amp;"),
            _ => out.push(c),
        }
    }
    out
}

fn fenced(language: &str, text: &str) -> Vec<String> {
    let fence_char = if language.contains('`') { '~' } else { '`' };
    let longest = text
        .split(|c| c != fence_char)
        .map(|run| run.chars().count())
        .max()
        .unwrap_or(0);
    let fence: String = std::iter::repeat_n(fence_char, (longest + 1).max(3)).collect();
    let mut lines = vec![format!("{fence}{}", info_string(language))];
    if !text.is_empty() {
        lines.extend(text.split('\n').map(str::to_string));
    }
    lines.push(fence);
    lines
}

/// A URL CommonMark accepts between `<` and `>`.
pub(crate) fn is_autolink(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once(':') else {
        return false;
    };
    let scheme_ok = (2..=32).contains(&scheme.len())
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'));
    scheme_ok
        && !rest
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>'))
}

fn embed(url: &str, env: &Env<'_>) -> String {
    if let Some(link) = LeafLink::parse(url)
        && let Some(target) = embedded_leaf(&link, env)
    {
        return format!("![[{target}]]");
    }
    if is_autolink(url) {
        return format!("<{url}>");
    }
    write_marker("embed", &[("url", url)])
}

fn embedded_leaf(link: &LeafLink, env: &Env<'_>) -> Option<String> {
    let path = match link.leaf {
        Some(id) => env.links.leaf_target(id)?.path,
        None => String::new(),
    };
    wikilink_target(&path, link.place.as_deref())
}

/// A name no wikilink can hold is kept by a marker.
fn pdf(file: &str, page: Option<NonZeroU32>, height: Option<NonZeroU32>) -> String {
    let settings: Vec<(&str, String)> = [("page", page), ("height", height)]
        .into_iter()
        .filter_map(|(name, value)| Some((name, value?.to_string())))
        .collect();
    if !is_pdf(file) || file.contains(['|', '[', ']', '#', '^', '\n']) {
        let mut attributes = vec![("file", file)];
        attributes.extend(settings.iter().map(|(name, value)| (*name, value.as_str())));
        return write_marker("pdf", &attributes);
    }
    let path = if file.contains('/') {
        file.to_string()
    } else {
        format!("{ASSETS_DIR}/{file}")
    };
    let settings: Vec<String> = settings
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let settings = if settings.is_empty() {
        String::new()
    } else {
        format!("#{}", settings.join("&"))
    };
    format!("![[{path}{settings}]]")
}

fn video(file: &str, width: ImageWidth) -> String {
    let pixels = match width {
        ImageWidth::Full => None,
        sized => Some(sized.pixels().to_string()),
    };
    if !is_video(file) || file.contains(['|', '[', ']', '#', '^', '\n']) {
        let mut attributes = vec![("file", file)];
        attributes.extend(pixels.iter().map(|pixels| ("width", pixels.as_str())));
        return write_marker("video", &attributes);
    }
    let folder = if file.contains('/') {
        String::new()
    } else {
        format!("{ASSETS_DIR}/")
    };
    let size = pixels.map_or_else(String::new, |pixels| format!("|{pixels}"));
    format!("![[{folder}{file}{size}]]")
}

fn verse(reference: &str, passage: Option<&VersePassage>, env: &Env<'_>) -> Vec<String> {
    let label = passage.map_or_else(|| reference.to_string(), VersePassage::label);
    let label = write_inline(
        &[InlineText {
            content: label,
            styles: vec![],
        }],
        env.links,
    );
    let mut lines = vec![format!("[!verse] {label} — {ONT_ATTRIBUTION}")];
    if let Some(passage) = passage.filter(|p| !p.verses.is_empty()) {
        for verse in &passage.verses {
            let text = write_inline(&passage_runs(&verse.runs), env.links).replace('\n', " ");
            lines.push(protect_edges(
                format!("{} {}", verse.n, text.trim()).trim_end(),
            ));
        }
        lines.push(String::new());
    }
    let url = VerseReference::parse(reference).map_or_else(
        |_| format!("{SITE_PASSAGE_ROOT}/{reference}"),
        |parsed| parsed.web_url(),
    );
    lines.push(format!("[{VERSE_LINK_TEXT}]({})", link_destination(&url)));
    lines
}

/// The reading text of a verse, as the ONT reader shows it: Hebrew as
/// `(translit / עברית)`, glosses left to the cache.
fn passage_runs(runs: &[PassageRun]) -> Vec<InlineText> {
    runs.iter()
        .filter_map(|run| match run {
            PassageRun::Text {
                text,
                italic,
                strong,
                ..
            } => {
                let mut styles = Vec::new();
                if *strong {
                    styles.push(InlineStyle::Bold);
                }
                if *italic {
                    styles.push(InlineStyle::Italic);
                }
                Some(InlineText {
                    content: text.clone(),
                    styles,
                })
            }
            PassageRun::Hebrew {
                transliteration: Some(t),
                hebrew,
            } => Some(InlineText {
                content: format!("({t} / {hebrew})"),
                styles: vec![],
            }),
            PassageRun::Hebrew {
                transliteration: None,
                hebrew,
            } => Some(InlineText {
                content: hebrew.clone(),
                styles: vec![],
            }),
            PassageRun::Gloss { .. } => None,
            PassageRun::LineBreak => Some(InlineText {
                content: " ".to_string(),
                styles: vec![],
            }),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_that_would_start_a_block_are_escaped() {
        assert_eq!(protect_line("- not a list"), "\\- not a list");
        assert_eq!(protect_line("+1"), "\\+1");
        assert_eq!(protect_line("==="), "\\===");
        assert_eq!(protect_line("12. not a list"), "12\\. not a list");
        assert_eq!(protect_line("3) nor this"), "3\\) nor this");
        assert_eq!(protect_line("2026 was"), "2026 was");
        assert_eq!(protect_line(" lead"), "&#32;lead");
        assert_eq!(protect_line("\t- tab"), "&#9;- tab");
        assert_eq!(protect_line("trail "), "trail&#32;");
        assert_eq!(protect_line(" "), "&#32;");
        assert_eq!(protect_line(""), "<br>");
    }

    #[test]
    fn fences_outgrow_the_code_they_hold() {
        assert_eq!(
            fenced("rust", "fn x() {}"),
            vec!["```rust", "fn x() {}", "```"]
        );
        assert_eq!(fenced("", "a ```` b"), vec!["`````", "a ```` b", "`````"]);
        assert_eq!(fenced("we`ird", ""), vec!["~~~we`ird", "~~~"]);
    }

    #[test]
    fn autolinks_need_a_scheme_and_no_blanks() {
        assert!(is_autolink("https://obsidian.md"));
        assert!(is_autolink("pinkha://leaf/x"));
        assert!(!is_autolink("a b:c"));
        assert!(!is_autolink("https://a b"));
        assert!(!is_autolink("x:y"));
        assert!(!is_autolink("no-scheme"));
    }
}
