//! Inline Markdown to rich text (`VAULT-FORMAT.md` §§ 5.3, 6.8, 7).
//!
//! A recursive reader: each emphasis, span or `<u>` opens a frame that ends
//! at its own closer. A frame that never finds its closer gives its opener
//! back as text — and is remembered as failed, so a line full of unmatched
//! `*` costs a quadratic scan, not an exponential one.
//!
//! What Pinkha cannot interpret — `#tag`, `[^1]`, `$x$`, `%%…%%`, `==…==`,
//! unknown HTML, links to headings — becomes a **raw** run that
//! keeps its exact source.

use std::collections::HashSet;

use crate::domain::leaf::{InlineStyle, InlineText};

use super::{LEAF_LINK_PREFIX, SeenLink, VaultLinks, colors};

/// Reads inline Markdown. `seen` collects the link targets resolved on the way.
pub(crate) fn parse_inline(
    text: &str,
    links: &dyn VaultLinks,
    seen: &mut Vec<SeenLink>,
) -> Vec<InlineText> {
    let mut reader = Reader {
        chars: text.chars().collect(),
        pos: 0,
        links,
        seen,
        failed: HashSet::new(),
        after_blank_entity: usize::MAX,
        start_is_blank: true,
    };
    let runs = reader.frame(&[], None).unwrap_or_default();
    merge(runs)
}

/// `![description](address)` filling a line, as `(description, address)`: a
/// picture that is a block of its own. An address in `<…>` or a title says it
/// is a paragraph that holds only a picture (§ 24.5).
pub(crate) fn lone_image(line: &str) -> Option<(String, String)> {
    let reader = Reader {
        chars: line.chars().collect(),
        pos: 0,
        links: &super::LinkTable::default(),
        seen: &mut Vec::new(),
        failed: HashSet::new(),
        after_blank_entity: usize::MAX,
        start_is_blank: true,
    };
    if !reader.starts_with(0, "![") || reader.starts_with(0, "![[") {
        return None;
    }
    let close = reader.matching_bracket(1)?;
    let target = reader.target(close + 1)?;
    let is_alone = target.end == reader.chars.len();
    let is_bare = target.title.is_none() && reader.at(close + 2) != Some('<');
    (is_alone && is_bare && !target.url.is_empty()).then(|| (reader.slice(2, close), target.url))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Closer {
    DoubleStar,
    DoubleUnderscore,
    Star,
    Underscore,
    Tilde,
    Underline,
    Code,
    Span,
}

impl Closer {
    fn text(self) -> &'static str {
        match self {
            Self::DoubleStar => "**",
            Self::DoubleUnderscore => "__",
            Self::Star => "*",
            Self::Underscore => "_",
            Self::Tilde => "~~",
            Self::Underline => "</u>",
            Self::Code => "</code>",
            Self::Span => "</span>",
        }
    }
}

struct Reader<'a, 'b> {
    chars: Vec<char>,
    pos: usize,
    links: &'a dyn VaultLinks,
    seen: &'b mut Vec<SeenLink>,
    failed: HashSet<(usize, Closer)>,
    /// The position just after an entity that decoded to a blank.
    after_blank_entity: usize,
    /// Whether the text starts after a blank: true for a whole text, false
    /// for a link's label, which starts after its `[` (#429).
    start_is_blank: bool,
}

struct Frame {
    runs: Vec<InlineText>,
    buffer: String,
    styles: Vec<InlineStyle>,
}

impl Frame {
    fn flush(&mut self) {
        if !self.buffer.is_empty() {
            self.runs.push(InlineText {
                content: std::mem::take(&mut self.buffer),
                styles: self.styles.clone(),
            });
        }
    }

    fn raw(&mut self, source: String) {
        self.flush();
        let mut styles = self.styles.clone();
        styles.push(InlineStyle::Raw);
        self.runs.push(InlineText {
            content: source,
            styles,
        });
    }

    fn extend(&mut self, runs: Vec<InlineText>) {
        self.flush();
        self.runs.extend(runs);
    }
}

impl Reader<'_, '_> {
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

    /// A blank before `pos` — in the source, or as an entity (`&#32;`)
    /// that the writer used to keep a leading space.
    fn previous_is_blank(&self) -> bool {
        match self.pos.checked_sub(1) {
            None => self.start_is_blank,
            Some(previous) => {
                self.pos == self.after_blank_entity
                    || self.at(previous).is_some_and(char::is_whitespace)
            }
        }
    }

    /// Reads until `closer` (consumed), or the end when there is none.
    /// `None` when the closer never comes.
    fn frame(&mut self, styles: &[InlineStyle], closer: Option<Closer>) -> Option<Vec<InlineText>> {
        let mut frame = Frame {
            runs: Vec::new(),
            buffer: String::new(),
            styles: styles.to_vec(),
        };
        loop {
            if self.pos >= self.chars.len() {
                if closer.is_some() {
                    return None;
                }
                frame.flush();
                return Some(frame.runs);
            }
            if let Some(closer) = closer
                && self.at_closer(closer)
            {
                self.pos += closer.text().chars().count();
                frame.flush();
                return Some(frame.runs);
            }
            self.step(&mut frame);
        }
    }

    fn at_closer(&self, closer: Closer) -> bool {
        let after = |len: usize| self.at(self.pos + len);
        let prev_solid = self.pos > 0 && !self.previous_is_blank();
        match closer {
            Closer::DoubleStar | Closer::Tilde => {
                prev_solid && self.starts_with(self.pos, closer.text())
            }
            Closer::Star => prev_solid && self.starts_with(self.pos, "*"),
            Closer::DoubleUnderscore | Closer::Underscore => {
                let len = closer.text().len();
                prev_solid
                    && self.starts_with(self.pos, closer.text())
                    && !after(len).is_some_and(char::is_alphanumeric)
            }
            Closer::Underline | Closer::Code | Closer::Span => {
                self.starts_with_ignore_case(self.pos, closer.text())
            }
        }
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
        let handled = match c {
            '\\' => self.escape(frame),
            '*' | '_' => self.emphasis(frame, c),
            '~' => {
                self.starts_with(self.pos, "~~")
                    && self.can_open(2, false)
                    && self.open(frame, 2, Closer::Tilde, InlineStyle::Strikethrough)
            }
            '`' => self.code_span(frame),
            '<' => self.html(frame),
            '[' => self.bracket(frame),
            '!' => self.bang(frame),
            '#' => self.tag(frame),
            '=' => self.delimited_raw(frame, "=="),
            '%' => self.delimited_raw(frame, "%%"),
            '$' => self.math(frame),
            '^' => {
                self.starts_with(self.pos, "^[")
                    && self
                        .matching_bracket(self.pos + 1)
                        .is_some_and(|end| self.take_raw(frame, end + 1))
            }
            '&' => self.entity(frame),
            _ => false,
        };
        if !handled {
            self.literal(frame);
        }
    }

    fn can_open(&self, len: usize, intraword_closed: bool) -> bool {
        let next_solid = self.at(self.pos + len).is_some_and(|n| !n.is_whitespace());
        let prev_ok = !intraword_closed
            || self.pos == 0
            || !self.at(self.pos - 1).is_some_and(char::is_alphanumeric);
        next_solid && prev_ok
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

    fn emphasis(&mut self, frame: &mut Frame, c: char) -> bool {
        let underscore = c == '_';
        let (double, single) = if underscore {
            (Closer::DoubleUnderscore, Closer::Underscore)
        } else {
            (Closer::DoubleStar, Closer::Star)
        };
        if self.at(self.pos + 1) == Some(c)
            && self.can_open(2, underscore)
            && self.open(frame, 2, double, InlineStyle::Bold)
        {
            return true;
        }
        self.can_open(1, underscore) && self.open(frame, 1, single, InlineStyle::Italic)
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
        frame.flush();
        frame.runs.push(InlineText {
            content: chaqaq::unpad_code(&source).to_string(),
            styles: [frame.styles.clone(), vec![InlineStyle::Code]].concat(),
        });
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
        if self.starts_with_ignore_case(pos, "<u>")
            && self.open(frame, 3, Closer::Underline, InlineStyle::Underline)
        {
            return true;
        }
        if self.starts_with_ignore_case(pos, "<code>")
            && self.open(frame, 6, Closer::Code, InlineStyle::Code)
        {
            return true;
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
            frame.flush();
            frame.runs.push(InlineText {
                content: url.clone(),
                styles: [frame.styles.clone(), vec![InlineStyle::Link(url)]].concat(),
            });
            self.pos = end + 1;
            return true;
        }
        let Some(end) = self.tag_end(pos) else {
            return false;
        };
        let tag = self.slice(pos, end + 1);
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
            frame.flush();
            frame.runs.push(InlineText {
                content: label.clone(),
                styles: vec![InlineStyle::Footnote(label)],
            });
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
        // A link to a heading or a block (`#`, `^`) has no Pinkha form.
        let resolved = if target.contains(['#', '^']) {
            None
        } else {
            self.links.leaf_by_target(target)
        };
        let Some(leaf) = resolved else {
            return self.take_raw(frame, end + 2);
        };
        self.seen.push(SeenLink::Leaf {
            target: target.to_string(),
            id: leaf.id,
        });
        let content = match alias {
            Some(alias) if !alias.is_empty() => alias.to_string(),
            _ => leaf.title,
        };
        frame.flush();
        frame.runs.push(InlineText {
            content,
            styles: [
                frame.styles.clone(),
                vec![InlineStyle::Link(format!("{LEAF_LINK_PREFIX}{}", leaf.id))],
            ]
            .concat(),
        });
        self.pos = end + 2;
        true
    }

    fn markdown_link(&mut self, frame: &mut Frame) -> bool {
        let pos = self.pos;
        let Some(close) = self.matching_bracket(pos) else {
            return false;
        };
        let Some(target) = self.target(close + 1) else {
            return false;
        };
        let url = self.resolve_destination(&target.url);
        let text: String = self.slice(pos + 1, close);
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
            chars: text.chars().collect(),
            pos: 0,
            links: self.links,
            seen: &mut *self.seen,
            failed: HashSet::new(),
            after_blank_entity: usize::MAX,
            start_is_blank: false,
        };
        inner.frame(styles, None).unwrap_or_default()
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
        loop {
            match self.at(i)? {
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
        Some((self.unescaped(from, i), i))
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
        if has_scheme || !destination.to_ascii_lowercase().ends_with(".md") {
            return destination.to_string();
        }
        let decoded = percent_decode(destination);
        let path = &decoded[..decoded.len() - 3];
        match self.links.leaf_by_target(path) {
            Some(leaf) => {
                self.seen.push(SeenLink::Leaf {
                    target: path.to_string(),
                    id: leaf.id,
                });
                format!("{LEAF_LINK_PREFIX}{}", leaf.id)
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
        let Some(target) = self.target(close + 1) else {
            return false;
        };
        let label = self.slice(pos + 2, close);
        // A picture is shown by its description; its styles mean nothing.
        let description: String = self
            .label(&label, &[])
            .iter()
            .map(|run| run.content.as_str())
            .collect();
        frame.flush();
        frame.runs.push(InlineText {
            content: if description.is_empty() {
                picture_name(&target.url)
            } else {
                description
            },
            styles: frame
                .styles
                .iter()
                .cloned()
                .chain([InlineStyle::Image(target.url)])
                .chain(target.title.map(InlineStyle::Title))
                .collect(),
        });
        self.pos = target.end;
        true
    }

    fn tag(&mut self, frame: &mut Frame) -> bool {
        if !self.previous_is_blank() {
            return false;
        }
        let body: Vec<char> = self.chars[self.pos + 1..]
            .iter()
            .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/'))
            .copied()
            .collect();
        if body.is_empty() || body.iter().all(char::is_ascii_digit) {
            return false;
        }
        let end = self.pos + 1 + body.len();
        self.take_raw(frame, end)
    }

    fn delimited_raw(&mut self, frame: &mut Frame, delimiter: &str) -> bool {
        let pos = self.pos;
        if !self.starts_with(pos, delimiter) {
            return false;
        }
        let len = delimiter.len();
        match self.find(pos + len, delimiter) {
            Some(end) if end > pos + len => self.take_raw(frame, end + len),
            _ => false,
        }
    }

    fn math(&mut self, frame: &mut Frame) -> bool {
        let pos = self.pos;
        if self.starts_with(pos, "$$") {
            return self.delimited_raw(frame, "$$");
        }
        if !self.at(pos + 1).is_some_and(|n| !n.is_whitespace()) {
            return false;
        }
        let mut i = pos + 1;
        while let Some(c) = self.at(i) {
            match c {
                '\\' => i += 1,
                '$' if self.at(i - 1).is_some_and(|p| !p.is_whitespace()) => {
                    return self.take_raw(frame, i + 1);
                }
                _ => {}
            }
            i += 1;
        }
        false
    }

    fn entity(&mut self, frame: &mut Frame) -> bool {
        let Some((text, end)) = self.entity_at(self.pos) else {
            return false;
        };
        let is_blank = text.chars().all(char::is_whitespace);
        frame.buffer.push_str(&text);
        self.pos = end;
        if is_blank {
            self.after_blank_entity = self.pos;
        }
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

pub(crate) fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = text.get(i + 1..i + 3)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Neighbouring runs with the same styles become one.
fn merge(runs: Vec<InlineText>) -> Vec<InlineText> {
    let mut out: Vec<InlineText> = Vec::with_capacity(runs.len());
    for run in runs {
        if run.content.is_empty() {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.styles == run.styles => last.content.push_str(&run.content),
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
            ("x #tag y", "#tag"),
            ("x ^[inline note] y", "^[inline note]"),
            ("x $e^{i\\pi}$ y", "$e^{i\\pi}$"),
            ("x $$a$$ y", "$$a$$"),
            ("x %%hidden%% y", "%%hidden%%"),
            ("x ==hl== y", "==hl=="),
            ("x <!-- c --> y", "<!-- c -->"),
            ("x <kbd> y", "<kbd>"),
            ("x ![[img.png]] y", "![[img.png]]"),
            ("x [[Note#^abc|t]] y", "[[Note#^abc|t]]"),
            ("x [[Missing]] y", "[[Missing]]"),
        ] {
            let runs = read(source);
            assert_eq!(runs.len(), 3, "{source}: {runs:?}");
            assert_eq!(runs[1], run(raw, vec![InlineStyle::Raw]), "{source}");
        }
        assert_eq!(read("#123 c#d"), vec![run("#123 c#d", vec![])]);
        assert_eq!(read("$ 5 and ``"), vec![run("$ 5 and ``", vec![])]);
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
