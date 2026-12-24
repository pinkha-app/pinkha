//! Which `*`, `_` and `~~` open and close, by CommonMark's rules
//! (<https://spec.commonmark.org/0.31.2/#emphasis-and-strong-emphasis>).

use std::collections::HashMap;

use crate::domain::leaf::{InlineStyle, InlineText};

/// What a stretch of inline Markdown was read as, before its emphasis is.
pub(crate) enum Item {
    Run(InlineText),
    Delimiter(Delimiter),
}

/// A run of the same delimiter.
#[derive(Debug, Clone)]
pub(crate) struct Delimiter {
    mark: char,
    /// How many are still to be matched, of how many there were.
    left: usize,
    length: usize,
    can_open: bool,
    can_close: bool,
}

/// What a delimiter stands against decides what it can do.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Blank,
    Punctuation,
    Word,
}

impl Side {
    fn of(c: Option<char>) -> Self {
        match c {
            None => Self::Blank,
            Some(c) if c.is_whitespace() => Self::Blank,
            Some(c) if is_word(c) || is_invisible(c) => Self::Word,
            Some(_) => Self::Punctuation,
        }
    }
}

/// A letter or a digit, or a sign written on one: a Hebrew vowel point is
/// part of its word, not punctuation.
pub(crate) fn is_word(c: char) -> bool {
    c.is_alphanumeric() || unicode_normalization::char::is_combining_mark(c)
}

/// Marks of direction, joiners, soft hyphens: neither blank nor punctuation.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

impl Delimiter {
    pub(crate) fn new(
        mark: char,
        length: usize,
        before: Option<char>,
        after: Option<char>,
    ) -> Self {
        let (before, after) = (Side::of(before), Side::of(after));
        let leans_right = after == Side::Word
            || (after != before && after != Side::Blank)
            || (after == Side::Punctuation && before == Side::Punctuation);
        let leans_left = before == Side::Word
            || (after != before && before != Side::Blank)
            || (after == Side::Punctuation && before == Side::Punctuation);
        // `after == Punctuation` against a word opens nothing, and the other
        // way round closes nothing.
        let opens = leans_right && !(after == Side::Punctuation && before == Side::Word);
        let closes = leans_left && !(before == Side::Punctuation && after == Side::Word);
        let (can_open, can_close) = match mark {
            // Inside a word, an underscore is a character of it.
            '_' => (
                opens && (!closes || before == Side::Punctuation),
                closes && (!opens || after == Side::Punctuation),
            ),
            '~' => (opens && length == 2, closes && length == 2),
            _ => (opens, closes),
        };
        Self {
            mark,
            left: length,
            length,
            can_open,
            can_close,
        }
    }

    /// Two runs that could each do both only match when their lengths do not
    /// add up to a multiple of three: `*a**b*` is `a**b` in italics.
    fn matches(&self, closer: &Self) -> bool {
        let is_ambiguous = self.can_close || closer.can_open;
        let is_multiple = |n: usize| n.is_multiple_of(3);
        self.can_open
            && self.left > 0
            && self.mark == closer.mark
            && (self.mark == '~'
                || !is_ambiguous
                || !is_multiple(self.length + closer.length)
                || (is_multiple(self.length) && is_multiple(closer.length)))
    }
}

/// A style over the items between two delimiters, both excluded.
struct Span {
    from: usize,
    to: usize,
    style: InlineStyle,
}

/// The runs of a frame, whose own styles are `base`.
pub(crate) fn resolve(mut items: Vec<Item>, base: &[InlineStyle]) -> Vec<InlineText> {
    let spans = spans(&mut items);
    items
        .into_iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let mut around: Vec<&Span> = spans
                .iter()
                .filter(|span| span.from < index && index < span.to)
                .collect();
            around.sort_by_key(|span| std::cmp::Reverse(span.to - span.from));
            let (content, own) = match item {
                Item::Run(run) => {
                    let own = run.styles.get(base.len()..).unwrap_or_default().to_vec();
                    (run.content, own)
                }
                Item::Delimiter(rest) if rest.left > 0 => {
                    (rest.mark.to_string().repeat(rest.left), Vec::new())
                }
                Item::Delimiter(_) => return None,
            };
            let mut styles = base.to_vec();
            for style in around.into_iter().map(|span| span.style.clone()).chain(own) {
                if !styles[base.len()..].contains(&style) {
                    styles.push(style);
                }
            }
            Some(InlineText { content, styles })
        })
        .collect()
}

fn spans(items: &mut [Item]) -> Vec<Span> {
    let mut spans = Vec::new();
    // The delimiters still in play, by their place among the items.
    let mut open: Vec<usize> = Vec::new();
    // Where looking for an opener is known to be useless, by kind of closer.
    let mut floors: HashMap<(char, bool, usize), usize> = HashMap::new();
    for index in 0..items.len() {
        while let Item::Delimiter(closer) = &items[index] {
            if !closer.can_close || closer.left == 0 {
                break;
            }
            let kind = (closer.mark, closer.can_open, closer.length % 3);
            let floor = floors.get(&kind).copied().unwrap_or(0);
            let found = open.iter().rposition(|&place| {
                place >= floor
                    && matches!(&items[place], Item::Delimiter(opener) if opener.matches(closer))
            });
            let Some(found) = found else {
                floors.insert(kind, index);
                break;
            };
            let place = open[found];
            let (Item::Delimiter(opener), mark) = (&items[place], closer.mark) else {
                break;
            };
            let used = if opener.left >= 2 && closer.left >= 2 {
                2
            } else {
                1
            };
            spans.push(Span {
                from: place,
                to: index,
                style: match (mark, used) {
                    ('~', _) => InlineStyle::Strikethrough,
                    (_, 2) => InlineStyle::Bold,
                    _ => InlineStyle::Italic,
                },
            });
            // What stands between the two can match nothing outside them.
            open.truncate(found + 1);
            for place in [place, index] {
                if let Item::Delimiter(delimiter) = &mut items[place] {
                    delimiter.left -= used;
                }
            }
            if matches!(&items[place], Item::Delimiter(opener) if opener.left == 0) {
                open.pop();
            }
        }
        if matches!(&items[index], Item::Delimiter(d) if d.can_open && d.left > 0) {
            open.push(index);
        }
    }
    spans
}
