//! Inline Markdown to rich text (`VAULT-FORMAT.md` §§ 5.3, 6.8, 7).
//!
//! One pass over the characters, then CommonMark's delimiter rules
//! ([`emphasis`](super::emphasis)) over the `*`, `_` and `~~` it met. Each
//! `<u>`, `<code>` or colour opens a frame that ends at its own closer; one
//! that never finds it gives its opener back, and is remembered as failed.
//!
//! What Pinkha cannot interpret — unknown HTML, links to headings — becomes a **raw** run that
//! keeps its exact source.

use std::collections::{HashMap, HashSet};

use crate::domain::aside;
use crate::domain::highlight;
use crate::domain::leaf::{Block, BlockContent, InlineStyle, InlineText};
use crate::domain::math;
use crate::domain::place::{LeafLink, percent_decode};

use super::addresses::{address_at, is_address_of};
use super::emphasis::{self, Delimiter, Item};
use super::{SeenLink, VaultLinks, colors};

/// The leaf and the place `[[target]]` names, and the leaf's title. `None`
/// when the vault has no such leaf.
pub(crate) fn resolve_wikilink(
    target: &str,
    links: &dyn VaultLinks,
    seen: &mut Vec<SeenLink>,
) -> Option<(LeafLink, String)> {
    let (path, place) = match target.split_once('#') {
        Some((path, place)) => (path, Some(place)),
        None => (target, None),
    };
    // `[[Leaf#]]` points nowhere; Obsidian trims the blanks we would lose.
    if path.contains('^') || place.is_some_and(|place| place.is_empty() || place != place.trim()) {
        return None;
    }
    let place = place.map(str::to_string);
    if path.is_empty() {
        return Some((LeafLink { leaf: None, place }, String::new()));
    }
    let leaf = links.leaf_by_target(path)?;
    seen.push(SeenLink::Leaf {
        target: path.to_string(),
        id: leaf.id,
    });
    Some((
        LeafLink {
            leaf: Some(leaf.id),
            place,
        },
        leaf.title,
    ))
}

/// Reads inline Markdown. `seen` collects the link targets resolved on the way.
pub(crate) fn parse_inline(
    text: &str,
    links: &dyn VaultLinks,
    seen: &mut Vec<SeenLink>,
) -> Vec<InlineText> {
    parse_inline_in(text, links, &Definitions::default(), seen)
}

/// [`parse_inline`] in a note whose reference links are defined.
pub(crate) fn parse_inline_in(
    text: &str,
    links: &dyn VaultLinks,
    definitions: &Definitions,
    seen: &mut Vec<SeenLink>,
) -> Vec<InlineText> {
    let mut reader = Reader::new(text, links, definitions, seen);
    let runs = reader.frame(&[], None).unwrap_or_default();
    merge(runs)
}

/// `![description](address)` filling a line, as `(description, address)`: a
/// picture that is a block of its own. An address in `<…>` or a title says it
/// is a paragraph that holds only a picture (§ 24.5).
pub(crate) fn lone_image(line: &str) -> Option<(String, String)> {
    let (links, definitions, mut seen) = (
        super::LinkTable::default(),
        Definitions::default(),
        Vec::new(),
    );
    let reader = Reader::new(line, &links, &definitions, &mut seen);
    if !reader.starts_with(0, "![") || reader.starts_with(0, "![[") {
        return None;
    }
    let close = reader.matching_bracket(1)?;
    let target = reader.target(close + 1)?;
    let is_alone = target.end == reader.chars.len();
    let is_bare = target.title.is_none() && reader.at(close + 2) != Some('<');
    (is_alone && is_bare && !target.url.is_empty()).then(|| (reader.slice(2, close), target.url))
}

/// The definition `[label]: address "title"` that starts at `lines[at]`, and
/// the index after it.
pub(crate) fn definition_at(lines: &[&str], at: usize) -> Option<(String, Definition, usize)> {
    let first = lines[at].trim_start_matches(' ');
    if lines[at].len() - first.len() > 3 || !first.starts_with('[') || first.starts_with("[^") {
        return None;
    }
    let text = lines[at..]
        .iter()
        .take_while(|line| !line.trim_matches([' ', '\t']).is_empty())
        .map(|line| line.trim_start_matches([' ', '\t']))
        .collect::<Vec<_>>()
        .join("\n");
    let (links, definitions, mut seen) = (
        super::LinkTable::default(),
        Definitions::default(),
        Vec::new(),
    );
    let reader = Reader::new(&text, &links, &definitions, &mut seen);
    let close = reader.label_end(0)?;
    let label = Definitions::key(&reader.slice(1, close));
    if label.is_empty() || reader.at(close + 1) != Some(':') {
        return None;
    }
    let start = reader.skip_blanks(close + 2);
    let (url, after) = if reader.at(start) == Some('<') {
        reader.bracketed_url(start + 1)?
    } else {
        reader.bare_url(start)?
    };
    if url.is_empty() && reader.at(start) != Some('<') {
        return None;
    }
    let line_end = |from: usize| {
        (from..=reader.chars.len())
            .find(|&i| !matches!(reader.at(i), Some(' ' | '\t')))
            .filter(|&i| matches!(reader.at(i), None | Some('\n')))
    };
    let next = reader.skip_blanks(after);
    let title = match reader.at(next) {
        Some(quote @ ('"' | '\'' | '(')) if next > after => reader
            .title(next + 1, if quote == '(' { ')' } else { quote })
            .and_then(|(title, end)| line_end(end).map(|end| (title, end))),
        _ => None,
    };
    // A title that is none is a text of its own, when it has its own line.
    let (title, end) = match title {
        Some((title, end)) => (Some(title), end),
        None => (None, line_end(after)?),
    };
    let taken = reader.chars[..end].iter().filter(|c| **c == '\n').count() + 1;
    Some((label, Definition { url, title }, at + taken))
}

/// Where the reference links of a note lead, by label.
#[derive(Debug, Default)]
pub(crate) struct Definitions(HashMap<String, Definition>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Definition {
    url: String,
    title: Option<String>,
}

impl Definitions {
    /// The definitions of a whole note, wherever they stand; the first one of
    /// a label wins.
    pub(crate) fn of(lines: &[&str]) -> Self {
        let inside: Vec<&str> = lines.iter().map(|line| without_containers(line)).collect();
        let mut found = Self::default();
        let mut fence: Option<&str> = None;
        let mut may_start = true;
        let mut at = 0;
        while at < inside.len() {
            let line = inside[at].trim_matches([' ', '\t']);
            let is_fence = line.starts_with("```") || line.starts_with("~~~");
            if fence.is_none()
                && opens_formula(line)
                && let Some(end) = formula_end(&inside, at)
            {
                may_start = true;
                at = end + 1;
                continue;
            }
            if fence.is_none() && aside::opens_comment(line) {
                may_start = true;
                at = aside::comment_end(&inside, at) + 1;
                continue;
            }
            match fence {
                Some(open) => {
                    if line.starts_with(open) {
                        fence = None;
                    }
                }
                None if is_fence => fence = line.get(..3),
                None if may_start => {
                    if let Some((label, definition, next)) = definition_at(&inside, at) {
                        found.0.entry(label).or_insert(definition);
                        at = next;
                        continue;
                    }
                }
                None => {}
            }
            // Inside a paragraph, `[a]: b` is text.
            may_start = line.is_empty() || line.starts_with('#') || is_fence;
            at += 1;
        }
        found
    }

    /// The definitions a leaf holds, in its raw blocks.
    pub(crate) fn in_blocks(blocks: &[Block]) -> Self {
        fn gather(blocks: &[Block], found: &mut Definitions) {
            for block in blocks {
                if let BlockContent::Raw { markdown } = &block.content {
                    let lines: Vec<&str> = markdown.lines().collect();
                    for (label, definition) in Definitions::of(&lines).0 {
                        found.0.entry(label).or_insert(definition);
                    }
                }
                gather(&block.children, found);
            }
        }
        let mut found = Self::default();
        gather(blocks, &mut found);
        found
    }

    pub(crate) fn get(&self, label: &str) -> Option<&Definition> {
        self.0.get(&Self::key(label))
    }

    /// Labels match whatever their case and their blanks.
    fn key(label: &str) -> String {
        label
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
            .replace('ß', "ss")
    }
}

/// A line without the marks of the quotes and items it is in.
fn without_containers(line: &str) -> &str {
    let mut line = line;
    loop {
        let inner = line.trim_start_matches([' ', '\t']);
        let rest = inner.strip_prefix('>').or_else(|| {
            ["- ", "* ", "+ "]
                .iter()
                .find_map(|marker| inner.strip_prefix(marker))
        });
        match rest {
            Some(rest) => line = rest,
            None => return line,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Closer {
    Underline,
    Code,
    Span,
    Strong,
    Emphasis,
    Deleted,
    Highlight,
    Mark,
}

impl Closer {
    fn text(self) -> &'static str {
        match self {
            Self::Underline => "</u>",
            Self::Code => "</code>",
            Self::Span => "</span>",
            Self::Strong => "</strong>",
            Self::Emphasis => "</em>",
            Self::Deleted => "</del>",
            Self::Highlight => "==",
            Self::Mark => "</mark>",
        }
    }
}

struct Reader<'a, 'b> {
    chars: Vec<char>,
    pos: usize,
    links: &'a dyn VaultLinks,
    definitions: &'a Definitions,
    seen: &'b mut Vec<SeenLink>,
    failed: HashSet<(usize, Closer)>,
    /// Inside the label of a link: an address there is only its text.
    in_label: bool,
}

struct Frame {
    items: Vec<Item>,
    buffer: String,
    styles: Vec<InlineStyle>,
}

impl Frame {
    fn new(styles: &[InlineStyle]) -> Self {
        Self {
            items: Vec::new(),
            buffer: String::new(),
            styles: styles.to_vec(),
        }
    }

    fn flush(&mut self) {
        if !self.buffer.is_empty() {
            self.items.push(Item::Run(InlineText {
                content: std::mem::take(&mut self.buffer),
                styles: self.styles.clone(),
            }));
        }
    }

    fn push(&mut self, content: String, own: impl IntoIterator<Item = InlineStyle>) {
        self.flush();
        let styles = self.styles.iter().cloned().chain(own).collect();
        self.items.push(Item::Run(InlineText { content, styles }));
    }

    fn ends_with(&self, style: &InlineStyle) -> bool {
        self.buffer.is_empty()
            && matches!(self.items.last(), Some(Item::Run(run)) if run.styles.contains(style))
    }

    fn raw(&mut self, source: String) {
        self.push(source, [InlineStyle::Raw]);
    }

    fn extend(&mut self, runs: Vec<InlineText>) {
        self.flush();
        self.items.extend(runs.into_iter().map(Item::Run));
    }

    fn finish(mut self) -> Vec<InlineText> {
        self.flush();
        emphasis::resolve(self.items, &self.styles)
    }
}

impl<'a, 'b> Reader<'a, 'b> {
    fn new(
        text: &str,
        links: &'a dyn VaultLinks,
        definitions: &'a Definitions,
        seen: &'b mut Vec<SeenLink>,
    ) -> Self {
        Self {
            chars: text.chars().collect(),
            pos: 0,
            links,
            definitions,
            seen,
            failed: HashSet::new(),
            in_label: false,
        }
    }

    fn at(&self, i: usize) -> Option<char> {
        self.chars.get(i).copied()
    }

    fn starts_with(&self, i: usize, s: &str) -> bool {
        (i..).zip(s.chars()).all(|(k, c)| self.at(k) == Some(c))
    }

    fn starts_with_ignore_case(&self, i: usize, s: &str) -> bool {
        (i..).zip(s.chars()).all(|(k, c)| {
            self.at(k)
                .is_some_and(|found| found.eq_ignore_ascii_case(&c))
        })
    }

    fn slice(&self, from: usize, to: usize) -> String {
        self.chars[from..to].iter().collect()
    }

    fn find(&self, from: usize, s: &str) -> Option<usize> {
        (from..self.chars.len()).find(|&i| self.starts_with(i, s))
    }

    /// Reads until `closer` (consumed), or the end when there is none.
    /// `None` when the closer never comes.
    fn frame(&mut self, styles: &[InlineStyle], closer: Option<Closer>) -> Option<Vec<InlineText>> {
        let mut frame = Frame::new(styles);
        loop {
            if self.pos >= self.chars.len() {
                if closer.is_some() {
                    return None;
                }
                return Some(frame.finish());
            }
            if let Some(closer) = closer
                && self.at_closer(closer)
            {
                self.pos += closer.text().chars().count();
                return Some(frame.finish());
            }
            self.step(&mut frame);
        }
    }

    fn at_closer(&self, closer: Closer) -> bool {
        // `==` closes after a character, as it opens before one.
        let is_against_text = closer != Closer::Highlight
            || self
                .pos
                .checked_sub(1)
                .and_then(|i| self.at(i))
                .is_some_and(|c| !c.is_whitespace());
        is_against_text && self.starts_with_ignore_case(self.pos, closer.text())
    }

    /// Tries to open a frame whose opener is `opener_len` characters long.
    fn open(
        &mut self,
        frame: &mut Frame,
        opener_len: usize,
        closer: Closer,
        style: InlineStyle,
    ) -> bool {
        let start = self.pos;
        if self.failed.contains(&(start, closer)) {
            return false;
        }
        self.pos += opener_len;
        let mut styles = frame.styles.clone();
        styles.push(style);
        match self.frame(&styles, Some(closer)) {
            Some(inner) if !inner.is_empty() => {
                frame.extend(inner);
                true
            }
            _ => {
                self.failed.insert((start, closer));
                self.pos = start;
                false
            }
        }
    }

    fn literal(&mut self, frame: &mut Frame) {
        if let Some(c) = self.at(self.pos) {
            frame.buffer.push(c);
        }
        self.pos += 1;
    }

    fn step(&mut self, frame: &mut Frame) {
        let Some(c) = self.at(self.pos) else {
            return;
        };
        if !self.in_label
            && c.is_ascii_alphanumeric()
            && let Some(address) = address_at(&self.chars, self.pos)
        {
            let text = self.slice(self.pos, address.end);
            frame.push(text, [InlineStyle::Link(address.url)]);
            self.pos = address.end;
            return;
        }
        let handled = match c {
            '\\' => self.escape(frame),
            '*' | '_' | '~' => self.delimiters(frame, c),
            '`' => self.code_span(frame),
            '<' => self.html(frame),
            '[' => self.bracket(frame),
            '!' => self.bang(frame),
            '=' => self.highlight(frame),
            '%' => self.comment(frame),
            '$' => self.math(frame),
            '^' => self.note(frame),
            '&' => self.entity(frame),
            _ => false,
        };
        if !handled {
            self.literal(frame);
        }
    }

    fn escape(&mut self, frame: &mut Frame) -> bool {
        match self.at(self.pos + 1) {
            Some(next) if next.is_ascii_punctuation() => {
                frame.buffer.push(next);
                self.pos += 2;
                true
            }
            // A backslash at the end of a line is a hard line break.
            Some('\n') => {
                frame.buffer.push('\n');
                self.pos += 2;
                true
            }
            _ => false,
        }
    }

    /// A run of `*`, `_` or `~`: what it opens and closes is known at the end
    /// of the frame.
    fn delimiters(&mut self, frame: &mut Frame, c: char) -> bool {
        let count = self.run_length(self.pos, c);
        let before = self.pos.checked_sub(1).and_then(|i| self.at(i));
        let after = self.at(self.pos + count);
        frame.flush();
        frame
            .items
            .push(Item::Delimiter(Delimiter::new(c, count, before, after)));
        self.pos += count;
        true
    }

    fn take_raw(&mut self, frame: &mut Frame, end: usize) -> bool {
        let source = self.slice(self.pos, end);
        frame.raw(source);
        self.pos = end;
        true
    }

    fn code_span(&mut self, frame: &mut Frame) -> bool {
        let fence = self.run_length(self.pos, '`');
        let Some(close) = self.code_span_close(self.pos) else {
            // No closing run: the backticks are text.
            for _ in 0..fence {
                self.literal(frame);
            }
            return true;
        };
        let source = self.slice(self.pos + fence, close).replace('\n', " ");
        frame.push(chaqaq::unpad_code(&source).to_string(), [InlineStyle::Code]);
        self.pos = close + fence;
        true
    }

    /// Where the fence that closes the code span opened at `open` starts.
    fn code_span_close(&self, open: usize) -> Option<usize> {
        let fence = self.run_length(open, '`');
        let mut i = open + fence;
        while i < self.chars.len() {
            let run = self.run_length(i, '`');
            if run == fence {
                return Some(i);
            }
            i += run.max(1);
        }
        None
    }

    fn run_length(&self, from: usize, c: char) -> usize {
        (from..self.chars.len())
            .take_while(|&i| self.at(i) == Some(c))
            .count()
    }

    fn html(&mut self, frame: &mut Frame) -> bool {
        let pos = self.pos;
        for (tag, closer, style) in [
            ("<u>", Closer::Underline, InlineStyle::Underline),
            ("<code>", Closer::Code, InlineStyle::Code),
            ("<strong>", Closer::Strong, InlineStyle::Bold),
            ("<em>", Closer::Emphasis, InlineStyle::Italic),
            ("<del>", Closer::Deleted, InlineStyle::Strikethrough),
            (
                "<mark>",
                Closer::Mark,
                InlineStyle::Highlight(highlight::DEFAULT.to_string()),
            ),
        ] {
            if self.starts_with_ignore_case(pos, tag) && self.open(frame, tag.len(), closer, style)
            {
                return true;
            }
        }
        for br in ["<br>", "<br/>", "<br />"] {
            if self.starts_with_ignore_case(pos, br) {
                frame.buffer.push('\n');
                self.pos += br.len();
                return true;
            }
        }
        if self.starts_with(pos, "<!--") {
            return self
                .find(pos + 4, "-->")
                .is_some_and(|end| self.take_raw(frame, end + 3));
        }
        if let Some(end) = self.autolink_end(pos) {
            let url = self.slice(pos + 1, end);
            frame.push(url.clone(), [InlineStyle::Link(url)]);
            self.pos = end + 1;
            return true;
        }
        let Some(end) = self.tag_end(pos) else {
            return false;
        };
        let inside = self.slice(pos + 1, end);
        let mail = format!("mailto:{inside}");
        if is_address_of(&inside, &mail) {
            frame.push(inside, [InlineStyle::Link(mail)]);
            self.pos = end + 1;
            return true;
        }
        let tag = self.slice(pos, end + 1);
        if let Some(name) = tag
            .strip_prefix("<mark class=\"pinkha-")
            .and_then(|rest| rest.strip_suffix("\">"))
        {
            let colour = highlight::canonical(name).to_string();
            let len = end + 1 - pos;
            if self.open(frame, len, Closer::Mark, InlineStyle::Highlight(colour)) {
                return true;
            }
        }
        if tag.to_ascii_lowercase().starts_with("<span")
            && let Some(color) = span_color(&tag)
        {
            let len = end + 1 - pos;
            if self.open(frame, len, Closer::Span, InlineStyle::Color(color)) {
                return true;
            }
        }
        self.take_raw(frame, end + 1)
    }

    /// `<scheme:…>`, CommonMark's autolink.
    fn autolink_end(&self, pos: usize) -> Option<usize> {
        let mut i = pos + 1;
        if !self.at(i).is_some_and(|c| c.is_ascii_alphabetic()) {
            return None;
        }
        while self
            .at(i)
            .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
        {
            i += 1;
        }
        let scheme_len = i - pos - 1;
        if !(2..=32).contains(&scheme_len) || self.at(i) != Some(':') {
            return None;
        }
        while let Some(c) = self.at(i) {
            if c == '>' {
                return Some(i);
            }
            if c.is_whitespace() || c.is_control() || c == '<' {
                return None;
            }
            i += 1;
        }
        None
    }

    /// The `>` closing an HTML tag that starts at `pos`.
    fn tag_end(&self, pos: usize) -> Option<usize> {
        let mut i = pos + 1;
        if self.at(i) == Some('/') {
            i += 1;
        }
        if !self.at(i).is_some_and(|c| c.is_ascii_alphabetic()) {
            return None;
        }
        while let Some(c) = self.at(i) {
            match c {
                '>' => return Some(i),
                '<' | '\n' => return None,
                _ => i += 1,
            }
        }
        None
    }

    fn bracket(&mut self, frame: &mut Frame) -> bool {
        let pos = self.pos;
        if self.starts_with(pos, "[[") {
            return self.wikilink(frame);
        }
        if self.starts_with(pos, "[^")
            && let Some(end) = self.matching_bracket(pos)
            && self.at(end + 1) != Some('(')
        {
            // A footnote mark; `[^x](url)` is a link whose text starts with `^`.
            let label = self.slice(pos + 2, end);
            if !is_footnote_label(&label) {
                return false;
            }
            frame.push(label.clone(), [InlineStyle::Footnote(label)]);
            self.pos = end + 1;
            return true;
        }
        self.markdown_link(frame)
    }

    fn matching_bracket(&self, open: usize) -> Option<usize> {
        let mut depth = 0usize;
        let mut i = open;
        while let Some(c) = self.at(i) {
            match c {
                '\\' => i += 1,
                // A bracket inside a code span closes nothing.
                '`' => {
                    let fence = self.run_length(i, '`');
                    i = self.code_span_close(i).unwrap_or(i) + fence;
                    continue;
                }
                // Nor inside a tag or an address in `<…>`.
                '<' => {
                    if let Some(end) = self.autolink_end(i).or_else(|| self.tag_end(i)) {
                        i = end;
                    }
                }
                '[' => depth += 1,
                ']' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
            i += 1;
        }
        None
    }

    fn wikilink(&mut self, frame: &mut Frame) -> bool {
        let pos = self.pos;
        let Some(end) = self.find(pos + 2, "]]") else {
            return false;
        };
        let inner = self.slice(pos + 2, end);
        if inner.is_empty() || inner.contains('\n') {
            return false;
        }
        let (target, alias) = match inner.split_once('|') {
            Some((target, alias)) => (target, Some(alias)),
            None => (inner.as_str(), None),
        };
        let Some((link, title)) = resolve_wikilink(target, self.links, self.seen) else {
            return self.take_raw(frame, end + 2);
        };
        let content = match alias {
            Some(alias) if !alias.is_empty() => alias.to_string(),
            _ => link.label(&title),
        };
        frame.push(content, [InlineStyle::Link(link.url())]);
        self.pos = end + 2;
        true
    }

    fn markdown_link(&mut self, frame: &mut Frame) -> bool {
        let pos = self.pos;
        let Some(close) = self.matching_bracket(pos) else {
            return false;
        };
        let Some(target) = self
            .target(close + 1)
            .or_else(|| self.reference(pos, close))
        else {
            return false;
        };
        let text: String = self.slice(pos + 1, close);
        // A link holds no other: the inner one is the link.
        let holds_a_link = self
            .label(&text, &[])
            .iter()
            .flat_map(|run| &run.styles)
            .any(|style| matches!(style, InlineStyle::Link(_)));
        if holds_a_link {
            return false;
        }
        let url = self.resolve_destination(&target.url);
        let mut styles = frame.styles.clone();
        styles.push(InlineStyle::Link(url));
        styles.extend(target.title.map(InlineStyle::Title));
        let runs = self.label(&text, &styles);
        frame.extend(runs);
        self.pos = target.end;
        true
    }

    /// What a label holds, read inside `styles`.
    fn label(&mut self, text: &str, styles: &[InlineStyle]) -> Vec<InlineText> {
        let mut inner = Reader {
            in_label: true,
            ..Reader::new(text, self.links, self.definitions, &mut *self.seen)
        };
        inner.frame(styles, None).unwrap_or_default()
    }

    /// `[text][label]`, `[text][]` or `[text]`, the brackets of `text` being
    /// at `open` and `close`: where its definition leads.
    fn reference(&mut self, open: usize, close: usize) -> Option<Target> {
        let shortcut = |end: usize| {
            let label = self.slice(open + 1, close);
            (self.label_end(open) == Some(close)).then_some((label, end))
        };
        let (label, end) = if self.starts_with(close + 1, "[]") {
            shortcut(close + 3)?
        } else if self.at(close + 1) == Some('[')
            && let Some(end) = self.label_end(close + 1)
        {
            (self.slice(close + 2, end), end + 1)
        } else {
            shortcut(close + 1)?
        };
        let definition = self.definitions.get(&label)?.clone();
        self.seen.push(SeenLink::Reference {
            label,
            definition: definition.clone(),
        });
        Some(Target {
            url: definition.url,
            title: definition.title,
            end,
        })
    }

    /// The `]` that ends the label of a reference: no bracket inside.
    fn label_end(&self, open: usize) -> Option<usize> {
        let mut i = open + 1;
        loop {
            match self.at(i)? {
                ']' => return Some(i),
                '[' => return None,
                '\\' => i += 2,
                _ => i += 1,
            }
        }
    }

    /// `(url)`, `(<url>)`, either with a title, starting at `open`.
    fn target(&self, open: usize) -> Option<Target> {
        if self.at(open) != Some('(') {
            return None;
        }
        let start = self.skip_blanks(open + 1);
        let (url, after) = if self.at(start) == Some('<') {
            self.bracketed_url(start + 1)?
        } else {
            self.bare_url(start)?
        };
        let next = self.skip_blanks(after);
        let (title, next) = match self.at(next) {
            Some(quote @ ('"' | '\'' | '(')) if next > after => {
                let (title, end) = self.title(next + 1, if quote == '(' { ')' } else { quote })?;
                (Some(title), self.skip_blanks(end))
            }
            _ => (None, next),
        };
        (self.at(next) == Some(')')).then_some(Target {
            url,
            title,
            end: next + 1,
        })
    }

    fn skip_blanks(&self, from: usize) -> usize {
        (from..)
            .find(|&i| !matches!(self.at(i), Some(' ' | '\t' | '\n')))
            .unwrap_or(from)
    }

    fn bracketed_url(&self, from: usize) -> Option<(String, usize)> {
        let mut i = from;
        loop {
            match self.at(i)? {
                '>' => return Some((self.unescaped(from, i), i + 1)),
                '\n' | '<' => return None,
                '\\' if self.at(i + 1).is_some_and(|c| c.is_ascii_punctuation()) => i += 2,
                _ => i += 1,
            }
        }
    }

    fn bare_url(&self, from: usize) -> Option<(String, usize)> {
        let mut i = from;
        let mut depth = 0usize;
        while let Some(c) = self.at(i) {
            match c {
                '\\' if self.at(i + 1).is_some_and(|c| c.is_ascii_punctuation()) => i += 1,
                ')' if depth == 0 => break,
                ')' => depth -= 1,
                '(' => depth += 1,
                ' ' | '\t' | '\n' if depth == 0 => break,
                c if c.is_ascii_control() || c == ' ' => return None,
                _ => {}
            }
            i += 1;
        }
        (depth == 0).then(|| (self.unescaped(from, i), i))
    }

    fn title(&self, from: usize, close: char) -> Option<(String, usize)> {
        let mut i = from;
        loop {
            match self.at(i)? {
                c if c == close => return Some((self.unescaped(from, i), i + 1)),
                '(' if close == ')' => return None,
                '\\' if self.at(i + 1).is_some_and(|c| c.is_ascii_punctuation()) => i += 2,
                _ => i += 1,
            }
        }
    }

    /// The text between two places, its escapes and entities read.
    fn unescaped(&self, from: usize, to: usize) -> String {
        let mut out = String::new();
        let mut i = from;
        while i < to {
            match self.chars[i] {
                '\\' if i + 1 < to && self.chars[i + 1].is_ascii_punctuation() => {
                    out.push(self.chars[i + 1]);
                    i += 2;
                }
                '&' => match self.entity_at(i).filter(|(_, end)| *end <= to) {
                    Some((text, end)) => {
                        out.push_str(&text);
                        i = end;
                    }
                    None => {
                        out.push('&');
                        i += 1;
                    }
                },
                c => {
                    out.push(c);
                    i += 1;
                }
            }
        }
        out
    }

    /// A relative `.md` path that names a leaf becomes a leaf link.
    fn resolve_destination(&mut self, destination: &str) -> String {
        let has_scheme = destination
            .split_once(':')
            .is_some_and(|(scheme, _)| !scheme.is_empty() && !scheme.contains('/'));
        let (file, place) = match destination.split_once('#') {
            Some((file, place)) => (file, Some(percent_decode(place))),
            None => (destination, None),
        };
        if has_scheme || !file.to_ascii_lowercase().ends_with(".md") {
            return destination.to_string();
        }
        let decoded = percent_decode(file);
        let path = &decoded[..decoded.len() - 3];
        match self.links.leaf_by_target(path) {
            Some(leaf) => {
                self.seen.push(SeenLink::Leaf {
                    target: path.to_string(),
                    id: leaf.id,
                });
                LeafLink {
                    leaf: Some(leaf.id),
                    place: place.filter(|place| !place.is_empty()),
                }
                .url()
            }
            None => destination.to_string(),
        }
    }

    fn bang(&mut self, frame: &mut Frame) -> bool {
        let pos = self.pos;
        if self.starts_with(pos, "![[") {
            return self
                .find(pos + 3, "]]")
                .is_some_and(|end| self.take_raw(frame, end + 2));
        }
        let Some(close) = (self.at(pos + 1) == Some('['))
            .then(|| self.matching_bracket(pos + 1))
            .flatten()
        else {
            return false;
        };
        let Some(target) = self
            .target(close + 1)
            .or_else(|| self.reference(pos + 1, close))
        else {
            return false;
        };
        let label = self.slice(pos + 2, close);
        // A picture is shown by its description; its styles mean nothing.
        let description: String = self
            .label(&label, &[])
            .iter()
            .map(|run| run.content.as_str())
            .collect();
        let content = if description.is_empty() {
            picture_name(&target.url)
        } else {
            description
        };
        frame.push(
            content,
            [InlineStyle::Image(target.url)]
                .into_iter()
                .chain(target.title.map(InlineStyle::Title)),
        );
        self.pos = target.end;
        true
    }

    /// `==text==`, or `==🟢text==` for one of the colours.
    fn highlight(&mut self, frame: &mut Frame) -> bool {
        let pos = self.pos;
        let is_inside_one = frame
            .styles
            .iter()
            .any(|style| matches!(style, InlineStyle::Highlight(_)));
        if !self.starts_with(pos, "==") || is_inside_one {
            return false;
        }
        let colour = self
            .at(pos + 2)
            .and_then(highlight::from_emoji)
            .filter(|_| !self.starts_with(pos + 3, "=="));
        let opener = if colour.is_some() { 3 } else { 2 };
        // `=== ` is a run of equal signs, not a highlight that opens.
        let opens = self
            .at(pos + opener)
            .is_some_and(|c| !c.is_whitespace() && c != '=');
        opens
            && self.open(
                frame,
                opener,
                Closer::Highlight,
                InlineStyle::Highlight(colour.unwrap_or(highlight::DEFAULT).to_string()),
            )
    }

    /// `$x^2$`, and `$$x^2$$` inside a text. As in Pandoc, `$5 and $10` is
    /// money: a formula touches its dollars, and no digit follows it.
    fn math(&mut self, frame: &mut Frame) -> bool {
        let pos = self.pos;
        let fence = if self.starts_with(pos, "$$") { 2 } else { 1 };
        let start = pos + fence;
        let mut i = start;
        let end = loop {
            match self.at(i) {
                None => return false,
                Some('\\') => i += 2,
                Some('$') if fence == 1 || self.at(i + 1) == Some('$') => break i,
                Some('\n') if fence == 1 => return false,
                Some(_) => i += 1,
            }
        };
        if end <= start {
            return false;
        }
        let is_blank = |c: Option<char>| c.is_none_or(char::is_whitespace);
        let is_money = is_blank(self.at(start))
            || is_blank(self.at(end - 1))
            || self.at(end + 1).is_some_and(|c| c.is_ascii_digit());
        if fence == 1 && is_money {
            return false;
        }
        let Some(formula) = math::inline_formula(&self.slice(start, end)) else {
            return false;
        };
        frame.push(formula, [InlineStyle::Math]);
        self.pos = end + fence;
        true
    }

    /// `%%…%%`, literal inside.
    fn comment(&mut self, frame: &mut Frame) -> bool {
        let start = self.pos + 2;
        if !self.starts_with(self.pos, "%%") {
            return false;
        }
        let Some(end) = self.find(start, "%%").filter(|end| *end > start) else {
            return false;
        };
        let text = aside::inline_source(&self.slice(start, end));
        // Two that touch are one, their words apart.
        let separator = if frame.ends_with(&InlineStyle::Comment) {
            " "
        } else {
            ""
        };
        frame.push(format!("{separator}{text}"), [InlineStyle::Comment]);
        self.pos = end + 2;
        true
    }

    /// `^[…]`, a note in the text. What it holds is read like any text.
    fn note(&mut self, frame: &mut Frame) -> bool {
        let pos = self.pos;
        if !self.starts_with(pos, "^[") {
            return false;
        }
        let Some(end) = self.matching_bracket(pos + 1) else {
            return false;
        };
        let text = self.slice(pos + 2, end);
        let mut styles = frame.styles.clone();
        styles.push(InlineStyle::Note);
        let mut inner = Reader {
            in_label: self.in_label,
            ..Reader::new(&text, self.links, self.definitions, &mut *self.seen)
        };
        let runs = inner.frame(&styles, None).unwrap_or_default();
        if runs.is_empty() {
            return false;
        }
        // Two that touch are one, their words apart.
        if frame.ends_with(&InlineStyle::Note) {
            frame.push("; ".to_string(), [InlineStyle::Note]);
        }
        frame.extend(runs);
        self.pos = end + 1;
        true
    }

    fn entity(&mut self, frame: &mut Frame) -> bool {
        let Some((text, end)) = self.entity_at(self.pos) else {
            return false;
        };
        frame.buffer.push_str(&text);
        self.pos = end;
        true
    }

    /// The text an entity stands for, and the place after it.
    fn entity_at(&self, pos: usize) -> Option<(String, usize)> {
        let name: String = self
            .chars
            .get(pos + 1..)?
            .iter()
            .take(32)
            .take_while(|c| c.is_ascii_alphanumeric() || **c == '#')
            .collect();
        let end = pos + 1 + name.chars().count();
        if name.is_empty() || self.at(end) != Some(';') {
            return None;
        }
        let number = |digits: &str, radix: u32, longest: usize| {
            (!digits.is_empty() && digits.len() <= longest)
                .then(|| u32::from_str_radix(digits, radix).ok())
                .flatten()
                .map(|n| code_point(n).to_string())
        };
        let text = match name.strip_prefix('#') {
            Some(digits) => match digits.strip_prefix(['x', 'X']) {
                Some(hex) => number(hex, 16, 6),
                None => number(digits, 10, 7),
            },
            None => super::entities::named(&name).map(str::to_string),
        }?;
        Some((text, end + 1))
    }
}

/// `$$` at the start of a line opens a block, unless a text follows the `$$`
/// that ends it.
pub(crate) fn opens_formula(line: &str) -> bool {
    line.trim_start_matches([' ', '\t'])
        .strip_prefix("$$")
        .is_some_and(|rest| {
            math::block_fence(rest).is_none_or(|end| rest[end + 2..].trim().is_empty())
        })
}

/// The line that ends the block opened at `lines[at]`: its own, or the next
/// one with `$$` at its end.
pub(crate) fn formula_end(lines: &[&str], at: usize) -> Option<usize> {
    let closes =
        |line: &str| math::block_fence(line).is_some_and(|end| line[end + 2..].trim().is_empty());
    let first = lines[at]
        .trim_start_matches([' ', '\t'])
        .strip_prefix("$$")?;
    if closes(first) {
        return Some(at);
    }
    (at + 1..lines.len()).find(|&k| closes(lines[k]))
}

/// What names a footnote: no blank and no bracket.
pub(crate) fn is_footnote_label(label: &str) -> bool {
    !label.is_empty() && !label.contains(|c: char| c.is_whitespace() || matches!(c, '[' | ']'))
}

struct Target {
    url: String,
    title: Option<String>,
    end: usize,
}

/// What stands for a picture nobody described: the name of its file.
fn picture_name(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("image")
        .to_string()
}

fn code_point(n: u32) -> char {
    char::from_u32(n)
        .filter(|&c| c != '\0')
        .unwrap_or('\u{FFFD}')
}

/// The colour of `<span style="color: …">` or `<span class="pinkha-…">`.
fn span_color(tag: &str) -> Option<String> {
    let attribute = |name: &str| -> Option<String> {
        let lower = tag.to_ascii_lowercase();
        let start = lower.find(&format!("{name}="))? + name.len() + 1;
        let rest = &tag[start..];
        let quote = rest.chars().next().filter(|q| matches!(q, '"' | '\''))?;
        let value = &rest[1..];
        let end = value.find(quote)?;
        Some(value[..end].to_string())
    };
    if let Some(style) = attribute("style") {
        let declaration = style.trim().trim_end_matches(';');
        let (property, value) = declaration.split_once(':')?;
        if property.trim().eq_ignore_ascii_case("color") {
            return colors::from_css(value).map(str::to_string);
        }
        return None;
    }
    let class = attribute("class")?;
    let name = class.trim().strip_prefix("pinkha-")?;
    (!name.is_empty() && !name.contains(char::is_whitespace)).then(|| colors::canonical(name))
}

/// The info string of a fence: no inline Markdown but escapes and entities.
pub(crate) fn unescape(text: &str) -> String {
    let (links, definitions, mut seen) = (
        super::LinkTable::default(),
        Definitions::default(),
        Vec::new(),
    );
    let reader = Reader::new(text, &links, &definitions, &mut seen);
    reader.unescaped(0, reader.chars.len())
}

/// Neighbouring runs with the same styles become one.
fn merge(runs: Vec<InlineText>) -> Vec<InlineText> {
    let mut out: Vec<InlineText> = Vec::with_capacity(runs.len());
    for run in runs {
        if run.content.is_empty() {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.styles == run.styles => {
                // Two formulas that touch: `\pi` and `x` are not `\pix`.
                if run.styles.contains(&InlineStyle::Math) {
                    last.content.push(' ');
                }
                last.content.push_str(&run.content);
            }
            _ => out.push(run),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::vault::leaf_format::{LinkTable, LinkTarget};
    use uuid::Uuid;

    fn read(text: &str) -> Vec<InlineText> {
        parse_inline(text, &LinkTable::default(), &mut Vec::new())
    }

    fn run(text: &str, styles: Vec<InlineStyle>) -> InlineText {
        InlineText {
            content: text.to_string(),
            styles,
        }
    }

    #[test]
    fn emphasis_in_all_its_spellings() {
        assert_eq!(
            read("a **b** *c* __d__ _e_ ~~f~~"),
            vec![
                run("a ", vec![]),
                run("b", vec![InlineStyle::Bold]),
                run(" ", vec![]),
                run("c", vec![InlineStyle::Italic]),
                run(" ", vec![]),
                run("d", vec![InlineStyle::Bold]),
                run(" ", vec![]),
                run("e", vec![InlineStyle::Italic]),
                run(" ", vec![]),
                run("f", vec![InlineStyle::Strikethrough]),
            ]
        );
        assert_eq!(
            read("***x***"),
            vec![run("x", vec![InlineStyle::Bold, InlineStyle::Italic])]
        );
        assert_eq!(
            read("**a*b***"),
            vec![
                run("a", vec![InlineStyle::Bold]),
                run("b", vec![InlineStyle::Bold, InlineStyle::Italic]),
            ]
        );
    }

    #[test]
    fn unmatched_and_intraword_delimiters_are_text() {
        assert_eq!(
            read("snake_case_name"),
            vec![run("snake_case_name", vec![])]
        );
        assert_eq!(read("2 * 3 ** 4"), vec![run("2 * 3 ** 4", vec![])]);
        assert_eq!(read("*open"), vec![run("*open", vec![])]);
        assert_eq!(read("****"), vec![run("****", vec![])]);
        assert_eq!(read("~single~"), vec![run("~single~", vec![])]);
        let many = "*a ".repeat(200);
        assert_eq!(read(&many), vec![run(&many, vec![])]);
    }

    #[test]
    fn html_underline_and_colour() {
        assert_eq!(
            read("<u>un **gras** souligné</u>"),
            vec![
                run("un ", vec![InlineStyle::Underline]),
                run("gras", vec![InlineStyle::Underline, InlineStyle::Bold]),
                run(" souligné", vec![InlineStyle::Underline]),
            ]
        );
        assert_eq!(
            read("<span style=\"color: #a2845e\">x</span><span class='pinkha-rouge'>y</span>"),
            vec![
                run("x", vec![InlineStyle::Color("brown".into())]),
                run("y", vec![InlineStyle::Color("red".into())]),
            ]
        );
        assert_eq!(read("a<br>b"), vec![run("a\nb", vec![])]);
        assert_eq!(
            read("<span style=\"font-weight: bold\">x</span>"),
            vec![
                run("<span style=\"font-weight: bold\">", vec![InlineStyle::Raw]),
                run("x", vec![]),
                run("</span>", vec![InlineStyle::Raw]),
            ]
        );
        assert_eq!(
            read("<u>never closed"),
            vec![
                run("<u>", vec![InlineStyle::Raw]),
                run("never closed", vec![])
            ]
        );
        assert_eq!(read("a < b"), vec![run("a < b", vec![])]);
    }

    #[test]
    fn obsidian_syntax_stays_raw() {
        for (source, raw) in [
            ("x <!-- c --> y", "<!-- c -->"),
            ("x <kbd> y", "<kbd>"),
            ("x ![[img.png]] y", "![[img.png]]"),
            ("x [[Note#^abc|t]] y", "[[Note#^abc|t]]"),
            ("x [[Missing]] y", "[[Missing]]"),
            ("x [[Note^abc]] y", "[[Note^abc]]"),
            ("x [[#]] y", "[[#]]"),
        ] {
            let runs = read(source);
            assert_eq!(runs.len(), 3, "{source}: {runs:?}");
            assert_eq!(runs[1], run(raw, vec![InlineStyle::Raw]), "{source}");
        }
        assert_eq!(read("#123 c#d"), vec![run("#123 c#d", vec![])]);
        assert_eq!(read("$ 5 and ``"), vec![run("$ 5 and ``", vec![])]);
    }

    #[test]
    fn formulas_and_money() {
        for (source, tex) in [
            ("x $e^{i\\pi}$ y", "e^{i\\pi}"),
            ("x $$ a $$ y", "a"),
            ("x $5x$ y", "5x"),
            ("x $a*b*c_1_$ y", "a*b*c_1_"),
            ("x $\\text{5\\$}$ y", "\\text{5\\$}"),
        ] {
            let math = run(tex, vec![InlineStyle::Math]);
            assert_eq!(read(source), [run("x ", vec![]), math, run(" y", vec![])]);
        }
        for source in [
            "$5 and $10",
            "$5/$10",
            "US$5 or A$6",
            "5 $ or 10 $",
            "$ x $",
            "$5\n6$",
            "$$",
            "$$$$",
        ] {
            assert_eq!(read(source), [run(source, vec![])]);
        }
        assert_eq!(
            read("$\\pi$$x$"),
            [run("\\pi x", vec![InlineStyle::Math])],
            "two that touch are one"
        );
    }

    #[test]
    fn escapes_and_entities() {
        assert_eq!(
            read("\\*a\\* \\q &amp; &#32;&#x41;&nbsp;&#0;"),
            vec![run("*a* \\q &  A\u{A0}\u{FFFD}", vec![])]
        );
        assert_eq!(read("a\\\nb"), vec![run("a\nb", vec![])]);
        assert_eq!(read("&#bad;"), vec![run("&#bad;", vec![])]);
    }

    #[test]
    fn links_of_every_kind() {
        let id = Uuid::new_v4();
        let mut table = LinkTable::default();
        table.leaves.insert(
            id,
            LinkTarget {
                path: "Recettes/Pain blanc".into(),
                title: "Pain blanc".into(),
                is_subpage: false,
            },
        );
        let mut seen = Vec::new();
        let leaf = InlineStyle::Link(format!("pinkha://leaf/{id}"));
        let runs = parse_inline(
            "[[Pain blanc]] [[Recettes/Pain blanc|le pain]] [x](Recettes/Pain%20blanc.md) [*e*](<a b>) <https://a.org>",
            &table,
            &mut seen,
        );
        assert_eq!(
            runs,
            vec![
                run("Pain blanc", vec![leaf.clone()]),
                run(" ", vec![]),
                run("le pain", vec![leaf.clone()]),
                run(" ", vec![]),
                run("x", vec![leaf]),
                run(" ", vec![]),
                run(
                    "e",
                    vec![InlineStyle::Link("a b".into()), InlineStyle::Italic]
                ),
                run(" ", vec![]),
                run(
                    "https://a.org",
                    vec![InlineStyle::Link("https://a.org".into())]
                ),
            ]
        );
        assert_eq!(seen.len(), 3);
        assert_eq!(
            read("[x](missing.md)"),
            vec![run("x", vec![InlineStyle::Link("missing.md".into())])]
        );
        assert_eq!(read("[x] (y)"), vec![run("[x] (y)", vec![])]);
        assert_eq!(
            read("[x](a \"title\")"),
            vec![run(
                "x",
                vec![
                    InlineStyle::Link("a".into()),
                    InlineStyle::Title("title".into())
                ]
            )]
        );
        assert_eq!(
            read("[x](a \"title)"),
            vec![run("[x](a \"title)", vec![])],
            "a title that never ends"
        );
    }

    #[test]
    fn pictures_in_the_text() {
        let image = |url: &str| InlineStyle::Image(url.into());
        assert_eq!(
            read("see ![a *cat*](cat.png \"mine\") here"),
            vec![
                run("see ", vec![]),
                run(
                    "a cat",
                    vec![image("cat.png"), InlineStyle::Title("mine".into())]
                ),
                run(" here", vec![]),
            ]
        );
        assert_eq!(
            read("[![build](https://e.org/b.svg)](https://e.org)"),
            vec![run(
                "build",
                vec![
                    InlineStyle::Link("https://e.org".into()),
                    image("https://e.org/b.svg")
                ]
            )]
        );
        assert_eq!(
            read("![](img/x.png?v=1)"),
            vec![run("x.png", vec![image("img/x.png?v=1")])],
            "a picture nobody described goes by its file's name"
        );
        assert_eq!(read("![x] y"), vec![run("![x] y", vec![])]);
    }
}
