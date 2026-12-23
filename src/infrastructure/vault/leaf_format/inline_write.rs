//! Rich text to inline Markdown (`VAULT-FORMAT.md` § 7).
//!
//! Nesting, outside in: Markdown link, colour, underline, highlight,
//! strikethrough, bold, italic, code — a fixed order, so one input always gives the same
//! bytes. Code is innermost because nothing is read inside a code span.
//! What is written is read again: emphasis that its neighbours would keep
//! from opening or closing (`a**"b"**`) is spelt as a tag instead.
//! A wikilink is the exception: its alias cannot hold Markdown, so its
//! styles surround it (`**[[Cible]]**`, § 5.3).

use crate::domain::aside;
use crate::domain::highlight;
use crate::domain::leaf::{InlineStyle, InlineText};
use crate::domain::math;
use crate::domain::place::{LeafLink, linked_leaf, percent_encode};
use crate::domain::tag::tag_at;

use std::collections::HashSet;

use super::addresses::{is_address_of, split_addresses};
use super::block_write::protect_line;
use super::inline_parse::parse_inline;
use super::{VaultLinks, colors};

/// The styles of a run, one field per kind: what the writer nests and what
/// N2 compares (a set, so order and duplicates vanish).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Style {
    pub link: Option<String>,
    pub color: Option<String>,
    pub underline: bool,
    /// The highlight's colour (`domain::highlight`).
    pub highlight: Option<String>,
    pub strike: bool,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub math: bool,
    pub image: Option<String>,
    pub footnote: Option<String>,
    pub title: Option<String>,
    pub raw: bool,
    pub comment: bool,
    pub note: bool,
}

impl Style {
    pub(crate) fn of(styles: &[InlineStyle]) -> Self {
        let mut style = Self::default();
        for s in styles {
            match s {
                InlineStyle::Bold => style.bold = true,
                InlineStyle::Italic => style.italic = true,
                InlineStyle::Underline => style.underline = true,
                InlineStyle::Strikethrough => style.strike = true,
                InlineStyle::Code => style.code = true,
                InlineStyle::Math => style.math = true,
                InlineStyle::Image(url) => {
                    style.image.get_or_insert_with(|| url.clone());
                }
                InlineStyle::Footnote(label) => {
                    style.footnote.get_or_insert_with(|| label.clone());
                }
                InlineStyle::Title(title) => {
                    style.title.get_or_insert_with(|| title.clone());
                }
                InlineStyle::Highlight(name) => {
                    style
                        .highlight
                        .get_or_insert_with(|| highlight::canonical(name).to_string());
                }
                InlineStyle::Raw => style.raw = true,
                InlineStyle::Comment => style.comment = true,
                InlineStyle::Note => style.note = true,
                InlineStyle::Link(url) => {
                    style.link.get_or_insert_with(|| url.clone());
                }
                InlineStyle::Color(name) => {
                    style.color.get_or_insert_with(|| colors::canonical(name));
                }
            }
        }
        // No style shows on what is not to be shown.
        if style.comment {
            return Self {
                comment: true,
                ..Self::default()
            };
        }
        // Source text is already Markdown: a fence around it would hide it.
        style.math &= !style.raw && style.image.is_none();
        style.code &= !style.raw && !style.math && style.image.is_none();
        // A mark is its label and nothing else: no style shows on it.
        if let Some(label) = style.footnote.filter(|_| !style.raw) {
            return Self {
                footnote: Some(label),
                ..Self::default()
            };
        }
        style.footnote = None;
        // N15: a title is that of a link or of a picture.
        if style.raw || (style.link.is_none() && style.image.is_none()) {
            style.title = None;
        }
        if style.raw {
            style.image = None;
        }
        style
    }

    fn without_emphasis(&self) -> Self {
        Self {
            bold: false,
            italic: false,
            strike: false,
            ..self.clone()
        }
    }

    fn has_emphasis(&self) -> bool {
        self.bold || self.italic || self.strike
    }
}

/// [`normalize_styles`], and N16: an address written bare is a link to itself.
pub(crate) fn normalize(runs: &[InlineText]) -> Vec<(String, Style)> {
    let mut pieces = Vec::new();
    for (text, style) in normalize_styles(runs) {
        let is_text = style.link.is_none()
            && style.image.is_none()
            && style.footnote.is_none()
            && !style.raw
            && !style.comment
            && !style.math
            && !style.code;
        if !is_text {
            push_piece(&mut pieces, &text, style);
            continue;
        }
        for (part, link) in split_addresses(&text) {
            push_with_plain_edges(
                &mut pieces,
                &part,
                &Style {
                    link,
                    ..style.clone()
                },
            );
        }
    }
    pieces
}

/// N2–N4: runs merged when their style sets are equal, empty runs dropped,
/// bold / italic / strikethrough taken off blanks at a run's edges, colours
/// by canonical name. A line break leaves its code span, which cannot hold
/// one (Markdown reads it as a space): `a⏎b` in code is two spans (N12).
pub(crate) fn normalize_styles(runs: &[InlineText]) -> Vec<(String, Style)> {
    let mut pieces: Vec<(String, Style)> = Vec::new();
    for run in runs {
        let mut style = Style::of(&run.styles);
        let content = run.content.replace("\r\n", "\n").replace('\r', "\n");
        if style.comment {
            push_piece(&mut pieces, &aside::inline_source(&content), style);
            continue;
        }
        style.note &= !style.raw || has_balanced_brackets(&content);
        if style.math {
            if let Some(formula) = math::inline_formula(&content) {
                let formula = if style.link.is_some() || style.note {
                    math::in_a_label(&formula)
                } else {
                    formula
                };
                push_piece(&mut pieces, &formula, style);
                continue;
            }
            // What no dollars can hold is the text it is.
            style = Style::of(
                &run.styles
                    .iter()
                    .filter(|s| **s != InlineStyle::Math)
                    .cloned()
                    .collect::<Vec<_>>(),
            );
        }
        if let Some(label) = &style.footnote {
            // One mark, whatever was typed in it, and once however many runs
            // it was cut into (N2).
            let is_repeated = pieces.last().is_some_and(|(_, last)| *last == style);
            if !content.is_empty() && !is_repeated {
                pieces.push((label.clone(), style.clone()));
            }
            continue;
        }
        if style.code || (style.highlight.is_some() && !style.raw && style.image.is_none()) {
            let plain = Style {
                code: false,
                highlight: None,
                ..style.without_emphasis()
            };
            for (i, line) in content.split('\n').enumerate() {
                if i > 0 {
                    push_piece(&mut pieces, "\n", plain.clone());
                }
                if style.code || !style.has_emphasis() {
                    push_piece(&mut pieces, line, style.clone());
                } else {
                    push_with_plain_edges(&mut pieces, line, &style);
                }
            }
        } else if style.has_emphasis() && !style.raw && style.image.is_none() {
            push_with_plain_edges(&mut pieces, &content, &style);
        } else {
            push_piece(&mut pieces, &content, style);
        }
    }
    trim_highlights(pieces)
}

/// Whether source text can stand between the brackets of a note.
fn has_balanced_brackets(source: &str) -> bool {
    let depth = source.chars().try_fold(0_usize, |depth, c| match c {
        '[' => Some(depth + 1),
        ']' => depth.checked_sub(1),
        '`' | '\\' => None,
        _ => Some(depth),
    });
    depth == Some(0)
}

/// A band stops at its first and last characters that are not blank; inside,
/// it runs under the blanks too.
fn trim_highlights(pieces: Vec<(String, Style)>) -> Vec<(String, Style)> {
    let mut out: Vec<(String, Style)> = Vec::with_capacity(pieces.len());
    let mut rest = pieces.as_slice();
    while let Some((_, first)) = rest.first() {
        let length = rest
            .iter()
            .take_while(|(_, style)| style.highlight == first.highlight)
            .count();
        let (group, after) = rest.split_at(length);
        rest = after;
        // Code and pictures are never blank to a marker pen.
        let blank_edge = |text: &str, style: &Style, from_end: bool| -> usize {
            let is_drawn = style.code || style.math || style.image.is_some();
            if style.highlight.is_none() || is_drawn || style.raw {
                0
            } else if from_end {
                text.len() - text.trim_end().len()
            } else {
                text.len() - text.trim_start().len()
            }
        };
        let is_blank =
            |(text, style): &(String, Style)| blank_edge(text, style, false) == text.len();
        let leading = group.iter().take_while(|piece| is_blank(piece)).count();
        let trailing = group[leading..]
            .iter()
            .rev()
            .take_while(|piece| is_blank(piece))
            .count();
        let last = group.len() - trailing;
        for (k, (text, style)) in group.iter().enumerate() {
            let bare = Style {
                highlight: None,
                ..style.clone()
            };
            let (from, to) = if k < leading || k >= last {
                (text.len(), text.len())
            } else {
                (
                    if k == leading {
                        blank_edge(text, style, false)
                    } else {
                        0
                    },
                    text.len()
                        - if k + 1 == last {
                            blank_edge(text, style, true)
                        } else {
                            0
                        },
                )
            };
            push_piece(&mut out, &text[..from], bare.clone());
            push_piece(&mut out, &text[from..to], style.clone());
            push_piece(&mut out, &text[to..], bare);
        }
    }
    out
}

/// Emphasis does not show on the blanks at its edges.
fn push_with_plain_edges(pieces: &mut Vec<(String, Style)>, text: &str, style: &Style) {
    let core = text.trim_matches(char::is_whitespace);
    let lead_len = text.len() - text.trim_start_matches(char::is_whitespace).len();
    push_piece(pieces, &text[..lead_len], style.without_emphasis());
    push_piece(pieces, core, style.clone());
    push_piece(
        pieces,
        &text[lead_len + core.len()..],
        style.without_emphasis(),
    );
}

fn push_piece(pieces: &mut Vec<(String, Style)>, text: &str, style: Style) {
    if text.is_empty() {
        return;
    }
    match pieces.last_mut() {
        Some((last, last_style)) if *last_style == style => {
            // N19: two formulas that touch are one.
            if style.math {
                last.push(' ');
            }
            last.push_str(text);
        }
        _ => pieces.push((text.to_string(), style)),
    }
}

/// A title, which names the file: its characters cannot change. A formula
/// that would need to be spelt otherwise is only its text there.
pub(crate) fn in_a_title(runs: &[InlineText]) -> Vec<InlineText> {
    let mut follows_a_formula = false;
    let mut runs = runs.to_vec();
    for run in runs.iter_mut().filter(|run| !run.content.is_empty()) {
        let is_formula = run.styles.contains(&InlineStyle::Math);
        let is_linked = run
            .styles
            .iter()
            .any(|s| matches!(s, InlineStyle::Link(_) | InlineStyle::Note));
        let is_kept = !follows_a_formula
            && math::inline_formula(&run.content).as_ref() == Some(&run.content)
            && (!is_linked || math::in_a_label(&run.content) == run.content);
        if is_formula && !is_kept {
            run.styles.retain(|style| *style != InlineStyle::Math);
        }
        follows_a_formula = is_formula && is_kept;
        if aside::inline_source(&run.content) != run.content {
            run.styles.retain(|style| *style != InlineStyle::Comment);
        }
    }
    runs
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum LinkMode {
    None,
    Markdown { url: String, title: Option<String> },
    Wiki { path: String, alias: Option<String> },
}

struct Piece {
    text: String,
    start: usize,
    style: Style,
    link: LinkMode,
    /// The text is an address, and the link leads there.
    is_address: bool,
}

/// Something written the light way: emphasis between stars, an address with
/// nothing around it, a character that only matters inside an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Light {
    level: usize,
    from: usize,
    to: usize,
}

/// Where inline Markdown is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Block,
    /// A cell of a table, where the backslash of a `\|` is read by the table.
    Cell,
}

/// Rich text as inline Markdown. Newlines stay `\n`: the block decides what
/// a line break becomes.
pub(crate) fn write_inline(runs: &[InlineText], links: &dyn VaultLinks) -> String {
    write(runs, links, Place::Block)
}

/// [`write_inline`] for a cell of a table.
pub(crate) fn write_cell(runs: &[InlineText], links: &dyn VaultLinks) -> String {
    write(&in_a_cell(runs), links, Place::Cell)
}

/// N19: a formula in a cell writes `\|` under its other name.
pub(crate) fn in_a_cell(runs: &[InlineText]) -> Vec<InlineText> {
    let mut runs = runs.to_vec();
    for run in &mut runs {
        if run.styles.contains(&InlineStyle::Math) {
            run.content = math::without_escaped_bars(&run.content);
        }
        if run.styles.contains(&InlineStyle::Comment) {
            run.content = run.content.replace("\\|", "\\ |");
        }
    }
    runs
}

fn write(runs: &[InlineText], links: &dyn VaultLinks, place: Place) -> String {
    let normalized = normalize(runs);
    let mut chars: Vec<char> = Vec::new();
    let mut raw: Vec<bool> = Vec::new();
    let mut piece_end: Vec<bool> = Vec::new();
    let mut pieces = Vec::with_capacity(normalized.len());
    for (text, style) in normalized {
        let start = chars.len();
        chars.extend(text.chars());
        let count = text.chars().count();
        let is_verbatim =
            style.raw || style.comment || style.code || style.math || style.footnote.is_some();
        raw.extend(std::iter::repeat_n(is_verbatim, count));
        piece_end.extend((0..count).map(|k| k + 1 == count));
        let link = classify_link(&text, &style, links);
        let is_address = matches!(&link, LinkMode::Markdown { url, title: None } if is_address_of(&text, url))
            && !is_verbatim
            && !(style.note && text.contains(['[', ']']))
            && style.image.is_none();
        pieces.push(Piece {
            text,
            start,
            style,
            link,
            is_address,
        });
    }
    let mut plan = escape_plan(&chars, &raw, &piece_end);
    escape_label_starts(&pieces, &chars, &mut plan);
    escape_highlight_starts(&pieces, &chars, &mut plan);
    escape_digits_after_formulas(&pieces, &chars, &mut plan);
    escape_percents_before_comments(&pieces, &mut plan);
    let refs: Vec<&Piece> = pieces.iter().collect();
    let mut emitter = Emitter {
        plan: &plan,
        place,
        spelt_out: HashSet::new(),
        light: Vec::new(),
    };
    loop {
        let mut out = String::new();
        emitter.light.clear();
        // A note is outside everything: no style goes on past its brackets.
        for group in refs.chunk_by(|a, b| a.style.note == b.style.note) {
            let is_note = group[0].style.note;
            out.push_str(if is_note { "^[" } else { "" });
            emit(group, 0, &mut emitter, &mut out);
            out.push_str(if is_note { "]" } else { "" });
        }
        let Some(misread) = first_misread(&out, &pieces, &emitter.light, links) else {
            return out;
        };
        emitter.spelt_out.insert((misread.level, misread.from));
    }
}

/// The light spelling to blame when `out` does not read as `pieces`.
fn first_misread(
    out: &str,
    pieces: &[Piece],
    light: &[Light],
    links: &dyn VaultLinks,
) -> Option<Light> {
    if light.is_empty() {
        return None;
    }
    // As the block will write it: its edges protected, and its line breaks
    // kept in a paragraph but spelt `<br>` in a heading or a cell.
    let as_lines: Vec<String> = out
        .split('\n')
        .map(|line| match line {
            "" => String::new(),
            line => protect_line(line),
        })
        .collect();
    let at = ["\n", "<br>"]
        .iter()
        .take(as_lines.len())
        .find_map(|line_break| first_difference(&as_lines.join(line_break), pieces, links))?;
    light.iter().copied().min_by_key(|spelling| {
        let distance = if at < spelling.from {
            spelling.from - at
        } else {
            (at + 1).saturating_sub(spelling.to)
        };
        (distance, spelling.level)
    })
}

/// The first character that `written` does not give back as `pieces` had it.
fn first_difference(written: &str, pieces: &[Piece], links: &dyn VaultLinks) -> Option<usize> {
    let read = normalize(&parse_inline(written, links, &mut Vec::new()));
    let mut read = read
        .iter()
        .flat_map(|(text, style)| text.chars().map(move |c| (c, visible(style))));
    let mut wanted = pieces
        .iter()
        .flat_map(|piece| piece.text.chars().map(|c| (c, visible(&piece.style))));
    let mut at = 0;
    loop {
        match (read.next(), wanted.next()) {
            (None, None) => return None,
            (read, wanted) if read == wanted => at += 1,
            _ => return Some(at),
        }
    }
}

/// What a light spelling can get wrong.
fn visible(style: &Style) -> (bool, bool, bool, Option<&str>, Option<&str>) {
    let web_link = style
        .link
        .as_deref()
        .filter(|url| linked_leaf(url).is_none());
    (
        style.bold,
        style.italic,
        style.strike,
        style.highlight.as_deref(),
        web_link,
    )
}

fn classify_link(text: &str, style: &Style, links: &dyn VaultLinks) -> LinkMode {
    let Some(url) = &style.link else {
        return LinkMode::None;
    };
    // The title of a linked picture is the picture's.
    let title = style.title.clone().filter(|_| style.image.is_none());
    let Some(link) = LeafLink::parse(url) else {
        return LinkMode::Markdown {
            url: url.clone(),
            title,
        };
    };
    let is_words = !style.raw && !style.code && !style.math && style.image.is_none();
    let is_unsafe = |text: &str| style.note && text.contains(BRACKET_TROUBLE);
    let wikilink = |path: &str| {
        let path = wikilink_target(path, link.place.as_deref())?;
        (is_words && title.is_none() && !is_unsafe(&path)).then_some(path)
    };
    let Some(id) = link.leaf else {
        // `[words](#heading)` is what other apps write: only a link with no
        // words of its own needs the wikilink.
        return match wikilink("").filter(|_| *url == link.url() && text == link.label("")) {
            Some(path) => LinkMode::Wiki { path, alias: None },
            None => LinkMode::Markdown {
                url: url.clone(),
                title,
            },
        };
    };
    let Some(target) = links.leaf_target(id) else {
        // A broken link stays readable and keeps its target (§ 5.3).
        return LinkMode::Markdown {
            url: link.url(),
            title,
        };
    };
    if let Some(path) = wikilink(&target.path) {
        if text == link.label(&target.title) {
            return LinkMode::Wiki { path, alias: None };
        }
        if alias_is_safe(text) && !is_unsafe(text) {
            return LinkMode::Wiki {
                path,
                alias: Some(text.to_string()),
            };
        }
    }
    let place = link
        .place
        .as_deref()
        .map(|place| format!("#{}", percent_encode(place)));
    LinkMode::Markdown {
        url: format!(
            "{}.md{}",
            percent_encode(&target.path),
            place.unwrap_or_default()
        ),
        title,
    }
}

/// `path#place`, when a wikilink can hold it.
pub(crate) fn wikilink_target(path: &str, place: Option<&str>) -> Option<String> {
    match place {
        None => Some(path.to_string()),
        Some(place) => alias_is_safe(place).then(|| format!("{path}#{place}")),
    }
}

/// What a wikilink cannot spell otherwise, and that would hide or move the
/// bracket that ends the note it is in.
const BRACKET_TROUBLE: [char; 5] = ['[', ']', '`', '<', '\\'];

/// An alias can hold any text but `]]`, `|`, a line break, a `]` at its end
/// or blanks at its edges (Obsidian trims them).
pub(crate) fn alias_is_safe(text: &str) -> bool {
    !text.is_empty()
        && !text.contains("]]")
        && !text.contains('|')
        && !text.contains('\n')
        && !text.ends_with(']')
        && text.trim() == text
}

/// `&name;` or `&#n;` at the start of `text`.
pub(crate) fn starts_entity(text: &str) -> bool {
    text.strip_prefix('&')
        .and_then(|rest| rest.split_once(';'))
        .is_some_and(|(name, _)| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '#')
        })
}

/// A link destination: bare when it can be, in `<…>` otherwise.
pub(crate) fn link_destination(url: &str) -> String {
    let bare = !url.is_empty()
        && !url.chars().any(|c| {
            c.is_whitespace() || c.is_control() || matches!(c, '(' | ')' | '<' | '>' | '\\')
        });
    let mut out = String::new();
    for (at, c) in url.char_indices() {
        match c {
            '<' | '>' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            // `&copy;` in an address is these six characters.
            '&' if starts_entity(&url[at..]) => out.push_str("&amp;"),
            _ => out.push(c),
        }
    }
    if bare { out } else { format!("<{out}>") }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Escape {
    None,
    Backslash,
    Ampersand,
    /// Its number: an emoji that would give a highlight its colour, a digit
    /// that would make money of a formula.
    Number,
    /// `&#93;`: a `]` that a backslash cannot keep apart (`- [\] ` is a task box).
    Bracket,
}

/// Which characters must be escaped so that they cannot open a syntax
/// (§ 7.4): those that always could, and the others only where they could.
/// Raw runs and code are never escaped. `piece_end` marks the last character of each
/// run: what follows it may be a delimiter (`[` of a link), unseen here.
fn escape_plan(chars: &[char], raw: &[bool], piece_end: &[bool]) -> Vec<Escape> {
    let n = chars.len();
    let at = |i: usize| chars.get(i).copied();
    (0..n)
        .map(|i| {
            if raw[i] {
                return Escape::None;
            }
            let c = chars[i];
            let before = i.checked_sub(1).and_then(at);
            let after = at(i + 1);
            let escape = match c {
                '\\' | '*' | '_' | '~' | '`' | '[' | ']' | '<' | '>' | '|' => true,
                // N17: a tag is written as one.
                '#' => tag_at(chars, i).is_none() && before.is_none_or(|b| !b.is_alphanumeric()),
                '=' => {
                    let is_at_a_seam = (piece_end[i] && i + 1 < n) || (i > 0 && piece_end[i - 1]);
                    is_at_a_seam || before == Some(c) || after == Some(c)
                }
                '%' => before == Some(c) || after == Some(c),
                // Always: an entity or a delimiter may stand between `$` and the blank after it.
                '$' => true,
                // `![` opens an image, `^[` an inline footnote.
                '!' => piece_end[i] && i + 1 < n,
                '^' if piece_end[i] && i + 1 < n => true,
                '^' => {
                    let rest: Vec<char> = chars[i + 1..]
                        .iter()
                        .take_while(|&&r| r != '\n')
                        .copied()
                        .collect();
                    !rest.is_empty() && rest.iter().all(|r| r.is_ascii_alphanumeric() || *r == '-')
                }
                '&' => {
                    let entity: Vec<char> = chars[i + 1..]
                        .iter()
                        .take_while(|r| r.is_ascii_alphanumeric() || **r == '#')
                        .copied()
                        .collect();
                    if !entity.is_empty() && at(i + 1 + entity.len()) == Some(';') {
                        return Escape::Ampersand;
                    }
                    false
                }
                _ => false,
            };
            if escape {
                Escape::Backslash
            } else {
                Escape::None
            }
        })
        .collect()
}

/// What opens a Markdown link's label must not read as block syntax once
/// the label stands first on a line (#454):
///
/// - `!`: after `> `, `[!…` is the header of an Obsidian callout;
/// - `]`: after `- `, `[\] ` is a task box with the status `\`, so the
///   bracket is written `&#93;`.
fn escape_label_starts(pieces: &[Piece], chars: &[char], plan: &mut [Escape]) {
    let mut previous: Option<&LinkMode> = None;
    for piece in pieces {
        let opens_label =
            matches!(piece.link, LinkMode::Markdown { .. }) && previous != Some(&piece.link);
        let is_verbatim = piece.style.raw
            || piece.style.code
            || piece.style.math
            || piece.style.footnote.is_some();
        if opens_label && !is_verbatim {
            match chars.get(piece.start) {
                Some('!') => plan[piece.start] = Escape::Backslash,
                Some(']') => plan[piece.start] = Escape::Bracket,
                _ => {}
            }
        }
        previous = Some(&piece.link);
    }
}

/// A highlight of the usual colour whose text starts with the emoji of another.
fn escape_highlight_starts(pieces: &[Piece], chars: &[char], plan: &mut [Escape]) {
    for piece in pieces {
        let is_plain = piece.style.highlight.as_deref() == Some(highlight::DEFAULT)
            && !piece.style.raw
            && !piece.style.math
            && !piece.style.code;
        let first = chars.get(piece.start).copied();
        if is_plain && first.and_then(highlight::from_emoji).is_some() {
            plan[piece.start] = Escape::Number;
        }
    }
}

/// `$x$5` would be money.
fn escape_digits_after_formulas(pieces: &[Piece], chars: &[char], plan: &mut [Escape]) {
    for pair in pieces.windows(2) {
        let after = &pair[1];
        let is_text = !after.style.raw && !after.style.code && !after.style.math;
        let starts_with_digit = chars.get(after.start).is_some_and(char::is_ascii_digit);
        if pair[0].style.math && is_text && starts_with_digit {
            plan[after.start] = Escape::Number;
        }
    }
}

/// `%` right before a comment would open it one character too soon.
fn escape_percents_before_comments(pieces: &[Piece], plan: &mut [Escape]) {
    for pair in pieces.windows(2) {
        let before = &pair[0];
        let is_text = !before.style.raw && !before.style.code && !before.style.math;
        if pair[1].style.comment && is_text && before.text.ends_with('%') {
            plan[pair[1].start - 1] = Escape::Backslash;
        }
    }
}

struct Emitter<'a> {
    plan: &'a [Escape],
    place: Place,
    /// The groups whose light spelling was misread, by level and start.
    spelt_out: HashSet<(usize, usize)>,
    /// The light spellings of what was just written.
    light: Vec<Light>,
}

/// The level of a character of an address in a text that is none.
const ADDRESS_MARK: usize = 7;

impl Emitter<'_> {
    /// Whether the `k`-th character of a text needs no escape where it could
    /// make an address of what it is in: `@`, `://`, `www.`.
    fn is_plain(&mut self, piece: &Piece, k: usize) -> bool {
        let mut around = piece.text.chars().skip(k.saturating_sub(1)).take(3);
        let before = if k == 0 { None } else { around.next() };
        let (c, after) = (around.next(), around.next());
        let could_matter = match c {
            Some('@') => true,
            Some(':') => after == Some('/'),
            Some('.') => before.is_some_and(|b| b.eq_ignore_ascii_case(&'w')),
            _ => false,
        };
        let from = piece.start + k;
        if !could_matter {
            return true;
        }
        let is_light = !self.spelt_out.contains(&(ADDRESS_MARK, from));
        if is_light {
            self.light.push(Light {
                level: ADDRESS_MARK,
                from,
                to: from + 1,
            });
        }
        is_light
    }

    /// Whether `group` can take the light spelling, which is then noted.
    fn is_light(&mut self, level: usize, group: &[&Piece]) -> bool {
        let (Some(first), Some(last)) = (group.first(), group.last()) else {
            return false;
        };
        let is_light = !self.spelt_out.contains(&(level, first.start));
        if is_light {
            self.light.push(Light {
                level,
                from: first.start,
                to: last.start + last.text.chars().count(),
            });
        }
        is_light
    }
}

fn emit(pieces: &[&Piece], level: usize, emitter: &mut Emitter<'_>, out: &mut String) {
    if level == 7 {
        for piece in pieces {
            emit_text(piece, emitter, out);
        }
        return;
    }
    let mut i = 0;
    while i < pieces.len() {
        let key = level_key(pieces[i], level);
        let mut j = i + 1;
        while j < pieces.len() && level_key(pieces[j], level) == key {
            j += 1;
        }
        let group = &pieces[i..j];
        match key {
            LevelKey::Absent => emit(group, level + 1, emitter, out),
            LevelKey::Link(..)
                if group.len() == 1 && group[0].is_address && emitter.is_light(level, group) =>
            {
                emit(group, level + 1, emitter, out);
            }
            LevelKey::Link(url, title) => {
                out.push('[');
                emit(group, level + 1, emitter, out);
                out.push(']');
                let target = target(&url, title.as_deref());
                if group[0].style.note {
                    out.push_str(&inside_brackets(&target));
                } else {
                    out.push_str(&target);
                }
            }
            LevelKey::Color(name) => {
                match colors::css_for(&name) {
                    Some(css) => out.push_str(&format!("<span style=\"color: {css}\">")),
                    None => out.push_str(&format!(
                        "<span class=\"pinkha-{}\">",
                        name.replace(['"', '<', '>', '&'], "-")
                    )),
                }
                emit(group, level + 1, emitter, out);
                out.push_str("</span>");
            }
            LevelKey::Highlight(name) => {
                let emoji = highlight::emoji_of(&name);
                let close = if emitter.is_light(level, group) {
                    out.push_str("==");
                    out.extend(emoji);
                    "=="
                } else {
                    match emoji {
                        Some(_) => out.push_str(&format!("<mark class=\"pinkha-{name}\">")),
                        None => out.push_str("<mark>"),
                    }
                    "</mark>"
                };
                emit(group, level + 1, emitter, out);
                out.push_str(close);
            }
            LevelKey::On => {
                let (open, close) = match level {
                    2 => ("<u>", "</u>"),
                    4 if emitter.is_light(level, group) => ("~~", "~~"),
                    4 => ("<del>", "</del>"),
                    5 if emitter.is_light(level, group) => ("**", "**"),
                    5 => ("<strong>", "</strong>"),
                    _ if emitter.is_light(level, group) => ("*", "*"),
                    _ => ("<em>", "</em>"),
                };
                out.push_str(open);
                emit(group, level + 1, emitter, out);
                out.push_str(close);
            }
        }
        i = j;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum LevelKey {
    Absent,
    On,
    Link(String, Option<String>),
    Color(String),
    Highlight(String),
}

fn level_key(piece: &Piece, level: usize) -> LevelKey {
    let on = |b: bool| if b { LevelKey::On } else { LevelKey::Absent };
    match level {
        0 => match &piece.link {
            LinkMode::Markdown { url, title } => LevelKey::Link(url.clone(), title.clone()),
            _ => LevelKey::Absent,
        },
        1 => piece
            .style
            .color
            .clone()
            .map_or(LevelKey::Absent, LevelKey::Color),
        2 => on(piece.style.underline),
        3 => piece
            .style
            .highlight
            .clone()
            .map_or(LevelKey::Absent, LevelKey::Highlight),
        4 => on(piece.style.strike),
        5 => on(piece.style.bold),
        _ => on(piece.style.italic),
    }
}

fn emit_text(piece: &Piece, emitter: &mut Emitter<'_>, out: &mut String) {
    if let LinkMode::Wiki { path, alias } = &piece.link {
        out.push_str("[[");
        out.push_str(path);
        if let Some(alias) = alias {
            out.push('|');
            out.push_str(alias);
        }
        out.push_str("]]");
        return;
    }
    if piece.style.code {
        // A paragraph that starts with `[`]:`](…)` defines a reference.
        let is_definition = piece.style.link.is_some() && piece.text.contains("]:");
        if is_definition || (emitter.place == Place::Cell && has_escaped_bar(&piece.text)) {
            out.push_str(&code_element(&piece.text));
        } else {
            out.push_str(&chaqaq::fence_code(&piece.text));
        }
        return;
    }
    if piece.style.math {
        out.push_str(&format!("${}$", piece.text));
        return;
    }
    if piece.style.comment {
        out.push_str(&format!("%%{}%%", piece.text));
        return;
    }
    if let Some(label) = &piece.style.footnote {
        out.push_str(&format!("[^{label}]"));
        return;
    }
    if piece.is_address && !emitter.spelt_out.contains(&(0, piece.start)) {
        out.push_str(&piece.text);
        return;
    }
    if piece.style.image.is_some() {
        out.push_str("![");
    }
    // The label of a link holds no other link.
    let is_verbatim = piece.style.raw || piece.link != LinkMode::None;
    for (k, c) in piece.text.chars().enumerate() {
        let planned = emitter.plan[piece.start + k];
        let escape = match planned {
            Escape::None if !is_verbatim && !emitter.is_plain(piece, k) => Escape::Backslash,
            planned => planned,
        };
        match escape {
            Escape::None => out.push(c),
            Escape::Backslash => {
                out.push('\\');
                out.push(c);
            }
            Escape::Ampersand => out.push_str("&amp;"),
            Escape::Bracket => out.push_str("&#93;"),
            Escape::Number => out.push_str(&format!("&#{};", u32::from(c))),
        }
    }
    if let Some(url) = &piece.style.image {
        out.push(']');
        // It may stand in the label of a link, which ends at a `]` and where a
        // backtick would open a code span.
        out.push_str(&inside_brackets(&target(url, piece.style.title.as_deref())));
    }
}

fn inside_brackets(target: &str) -> String {
    let mut out = String::with_capacity(target.len());
    for c in target.chars() {
        if matches!(c, '[' | ']' | '`') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `(url "title")`, what follows the label of a link or of an image.
fn target(url: &str, title: Option<&str>) -> String {
    let title = title.map_or_else(String::new, |title| {
        let escaped = title
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('&', "&amp;")
            // With a `>` further on it would be a tag, which hides the end of
            // the note the link is in.
            .replace('<', "&lt;")
            // A blank line would end the paragraph the title is in.
            .replace('\n', "&#10;");
        format!(" \"{escaped}\"")
    });
    format!("({}{title})", link_destination(url))
}

/// `\|` as code: in a table, the backslash would be taken for the escape of
/// the bar whatever is put before it.
fn has_escaped_bar(text: &str) -> bool {
    let mut escaped = false;
    text.chars().any(|c| {
        let found = c == '|' && escaped;
        escaped = c == '\\' && !escaped;
        found
    })
}

/// Code as an HTML element, whose text is inline Markdown like any other and
/// can be escaped.
fn code_element(text: &str) -> String {
    let mut out = String::from("<code>");
    for c in text.chars() {
        if c.is_ascii_punctuation() {
            out.push('\\');
        }
        out.push(c);
    }
    out.push_str("</code>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::vault::leaf_format::{LinkTable, LinkTarget};
    use uuid::Uuid;

    fn run(text: &str, styles: Vec<InlineStyle>) -> InlineText {
        InlineText {
            content: text.to_string(),
            styles,
        }
    }

    fn plain(runs: &[InlineText]) -> String {
        write_inline(runs, &LinkTable::default())
    }

    #[test]
    fn styles_nest_in_the_fixed_order() {
        let runs = [
            run("Du ", vec![]),
            run("gras", vec![InlineStyle::Bold]),
            run(", ", vec![]),
            run(
                "tout",
                vec![
                    InlineStyle::Italic,
                    InlineStyle::Bold,
                    InlineStyle::Underline,
                    InlineStyle::Strikethrough,
                    InlineStyle::Color("rouge".into()),
                    InlineStyle::Link("https://obsidian.md".into()),
                ],
            ),
        ];
        assert_eq!(
            plain(&runs),
            "Du **gras**, [<span style=\"color: var(--color-red)\"><u>~~***tout***~~</u></span>](https://obsidian.md)"
        );
    }

    #[test]
    fn neighbours_share_their_common_wrapper() {
        let runs = [
            run("a", vec![InlineStyle::Bold]),
            run("b", vec![InlineStyle::Bold, InlineStyle::Italic]),
        ];
        assert_eq!(plain(&runs), "**a*b***");
    }

    #[test]
    fn edge_blanks_leave_bold_italic_and_strike() {
        let runs = [run(
            " mot ",
            vec![InlineStyle::Bold, InlineStyle::Underline],
        )];
        assert_eq!(plain(&runs), "<u> **mot** </u>");
    }

    #[test]
    fn syntax_characters_are_escaped_only_where_they_could_open() {
        assert_eq!(
            plain(&[run("a*b_c [x] <y> |", vec![])]),
            "a\\*b\\_c \\[x\\] \\<y\\> \\|"
        );
        assert_eq!(plain(&[run("#tag c#", vec![])]), "#tag c#");
        assert_eq!(plain(&[run("a == b = c", vec![])]), "a \\=\\= b = c");
        assert_eq!(plain(&[run("50 % and %%", vec![])]), "50 % and \\%\\%");
        assert_eq!(plain(&[run("$5 and 5 $", vec![])]), "\\$5 and 5 \\$");
        assert_eq!(plain(&[run("x ^abc", vec![])]), "x \\^abc");
        assert_eq!(plain(&[run("x ^abc d", vec![])]), "x ^abc d");
        assert_eq!(plain(&[run("&nbsp; & co", vec![])]), "&amp;nbsp; & co");
        assert_eq!(plain(&[run("back\\slash", vec![])]), "back\\\\slash");
    }

    #[test]
    fn raw_runs_are_written_verbatim() {
        let runs = [run("see ", vec![]), run("#tag", vec![InlineStyle::Raw])];
        assert_eq!(plain(&runs), "see #tag");
    }

    #[test]
    fn formulas_stand_between_dollars() {
        let math = |tex: &str, mut styles: Vec<InlineStyle>| {
            styles.push(InlineStyle::Math);
            run(tex, styles)
        };
        assert_eq!(
            plain(&[math("a_1*b", vec![]), run("5 $", vec![])]),
            "$a_1*b$&#53; \\$"
        );
        assert_eq!(plain(&[math("a", vec![]), math("b", vec![])]), "$a b$");
        assert_eq!(plain(&[math("a$b", vec![])]), "a\\$b", "no formula");
        assert_eq!(plain(&[math("x", vec![InlineStyle::Bold])]), "**$x$**");
        assert_eq!(
            plain(&[math("[0,1[", vec![InlineStyle::Link("https://a.b".into())])]),
            "[$\\lbrack 0,1\\lbrack$](https://a.b)"
        );
        assert_eq!(
            write_cell(&[math("\\|x|", vec![])], &LinkTable::default()),
            "$\\Vert x|$"
        );
    }

    #[test]
    fn code_is_fenced_and_never_escaped() {
        let code = |text: &str| plain(&[run(text, vec![InlineStyle::Code])]);
        assert_eq!(code("a*b_c [x] \\"), "`a*b_c [x] \\`");
        assert_eq!(code("a`b"), "``a`b``");
        assert_eq!(code("`"), "`` ` ``");
        assert_eq!(code(" a "), "`  a  `");
        assert_eq!(code(" "), "` `");
        assert_eq!(code("a\nb"), "`a`\n`b`");
        assert_eq!(
            plain(&[run(
                "x",
                vec![
                    InlineStyle::Code,
                    InlineStyle::Bold,
                    InlineStyle::Link("https://a.b".into())
                ]
            )]),
            "[**`x`**](https://a.b)"
        );
    }

    #[test]
    fn leaf_links_become_wikilinks_or_fall_back() {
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
        let link = || InlineStyle::Link(format!("pinkha://leaf/{id}"));
        let write = |runs: &[InlineText]| write_inline(runs, &table);
        assert_eq!(
            write(&[run("Pain blanc", vec![link()])]),
            "[[Recettes/Pain blanc]]"
        );
        assert_eq!(
            write(&[run("le pain", vec![link(), InlineStyle::Bold])]),
            "**[[Recettes/Pain blanc|le pain]]**"
        );
        assert_eq!(
            write(&[run("a|b", vec![link()])]),
            "[a\\|b](Recettes/Pain%20blanc.md)"
        );
        let missing = Uuid::new_v4();
        assert_eq!(
            write(&[run(
                "x",
                vec![InlineStyle::Link(format!("pinkha://doc/{missing}"))]
            )]),
            format!("[x](pinkha://leaf/{missing})")
        );
    }

    #[test]
    fn destinations_with_spaces_or_parentheses_are_bracketed() {
        assert_eq!(link_destination("https://a.org/x"), "https://a.org/x");
        assert_eq!(link_destination("a b"), "<a b>");
        assert_eq!(link_destination("f(x)"), "<f(x)>");
        assert_eq!(link_destination("<\\>"), "<\\<\\\\\\>>");
        assert_eq!(link_destination(""), "<>");
    }

    #[test]
    fn colours_off_the_palette_use_a_class() {
        let runs = [run("x", vec![InlineStyle::Color("teal".into())])];
        assert_eq!(plain(&runs), "<span class=\"pinkha-teal\">x</span>");
    }
}
