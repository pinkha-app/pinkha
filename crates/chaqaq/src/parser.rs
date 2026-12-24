use crate::{InlineStyle, InlineText};

/// A two-sided marker: everything between an opening and a closing one takes
/// its style.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Marker {
    Bold,
    Italic,
    Underline,
    Strikethrough,
}

impl Marker {
    /// The order styles are listed in on a run.
    const ALL: [Marker; 4] = [
        Marker::Bold,
        Marker::Italic,
        Marker::Underline,
        Marker::Strikethrough,
    ];

    fn at(chars: &[char], pos: usize) -> Option<Marker> {
        let doubled = chars.get(pos + 1) == chars.get(pos);
        match chars.get(pos)? {
            '*' if doubled => Some(Marker::Bold),
            '~' if doubled => Some(Marker::Strikethrough),
            '_' if doubled => Some(Marker::Underline),
            '_' => Some(Marker::Italic),
            _ => None,
        }
    }

    fn literal(self) -> &'static str {
        match self {
            Marker::Bold => "**",
            Marker::Italic => "_",
            Marker::Underline => "__",
            Marker::Strikethrough => "~~",
        }
    }

    fn style(self) -> InlineStyle {
        match self {
            Marker::Bold => InlineStyle::Bold,
            Marker::Italic => InlineStyle::Italic,
            Marker::Underline => InlineStyle::Underline,
            Marker::Strikethrough => InlineStyle::Strikethrough,
        }
    }
}

enum Piece {
    Text(String),
    Marker {
        kind: Marker,
        can_open: bool,
        can_close: bool,
        /// Whether it is one half of a pair. A marker without its other half
        /// is text.
        paired: bool,
    },
    /// A complete link, colour or code span. The markers around it add to
    /// its style.
    Styled(InlineText),
}

/// Parses inline shorthands into styled runs.
///
/// - `**bold**`, `_italic_`, `__underline__`, `~~strikethrough~~`, combinable
/// - `{color:text}` → `Color("color")`, for any one-word name
/// - `[text](url)` → `Link(url)`
/// - `` `code` `` → `Code`, as CommonMark delimits it: a longer fence may hold
///   backticks, and nothing inside is read as markup
///
/// **Only complete markup is consumed.** Anything else is text and comes out
/// verbatim, brackets included: `[text]`, `a [b`, `{10:30}`, `snake_case`,
/// `____`, an unclosed `**`. Markers follow CommonMark's idea of flanking: an
/// opening one touches the text after it, a closing one the text before it,
/// and underscores inside a word are part of the word.
pub fn parse_inline(input: &str) -> Vec<InlineText> {
    parse_inline_with(input, |name| {
        name.starts_with(char::is_alphabetic)
            && name.chars().all(|c| c.is_alphanumeric() || c == '-')
    })
}

/// [`parse_inline`] for a caller that knows its colours: `{name:text}` is a
/// colour only when `is_color(name)`, and plain text otherwise.
pub fn parse_inline_with(input: &str, is_color: impl Fn(&str) -> bool) -> Vec<InlineText> {
    let chars: Vec<char> = input.chars().collect();
    let mut pieces = split(&chars, &is_color);
    let pairs = pair_markers(&mut pieces);
    release_empty_pairs(&mut pieces, pairs);
    render(pieces)
}

fn split(chars: &[char], is_color: &impl Fn(&str) -> bool) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut pos = 0;
    while let Some(&ch) = chars.get(pos) {
        let complete = match ch {
            '[' => link_at(chars, pos),
            '{' => color_at(chars, pos, is_color),
            '`' => code_at(chars, pos),
            _ => None,
        };
        if let Some((run, end)) = complete {
            pieces.push(Piece::Styled(run));
            pos = end;
        } else if ch == '`' {
            // No closing fence: the whole run of backticks is text.
            let end = pos + fence_len(chars, pos);
            push_text(&mut pieces, &chars[pos..end]);
            pos = end;
        } else if let Some(kind) = Marker::at(chars, pos) {
            let end = pos + kind.literal().len();
            let before = pos.checked_sub(1).and_then(|i| chars.get(i)).copied();
            let after = chars.get(end).copied();
            pieces.push(marker_piece(kind, before, after));
            pos = end;
        } else {
            push_text(&mut pieces, &[ch]);
            pos += 1;
        }
    }
    pieces
}

fn push_text(pieces: &mut Vec<Piece>, chars: &[char]) {
    match pieces.last_mut() {
        Some(Piece::Text(text)) => text.extend(chars),
        _ => pieces.push(Piece::Text(chars.iter().collect())),
    }
}

fn fence_len(chars: &[char], start: usize) -> usize {
    chars[start..].iter().take_while(|c| **c == '`').count()
}

/// A code span starting at `open`, and the position after it. It closes on a
/// run of exactly as many backticks; one blank is taken off each side when
/// both are there, which is how a span can start with a backtick.
fn code_at(chars: &[char], open: usize) -> Option<(InlineText, usize)> {
    let fence = fence_len(chars, open);
    let start = open + fence;
    let mut pos = start;
    while pos < chars.len() {
        let run = fence_len(chars, pos);
        if run == fence {
            let content: String = chars[start..pos].iter().collect();
            let run = InlineText {
                content: unpad_code(&content).to_string(),
                styles: vec![InlineStyle::Code],
            };
            return Some((run, pos + fence));
        }
        pos += run.max(1);
    }
    None
}

/// The text of a code span, without the padding its fences may need.
pub fn unpad_code(content: &str) -> &str {
    let padded = content.starts_with(' ') && content.ends_with(' ') && content.len() > 1;
    if padded && !content.trim_matches(' ').is_empty() {
        &content[1..content.len() - 1]
    } else {
        content
    }
}

fn marker_piece(kind: Marker, before: Option<char>, after: Option<char>) -> Piece {
    let touches = |side: Option<char>| side.is_some_and(|c| !c.is_whitespace());
    let word = |side: Option<char>| side.is_some_and(char::is_alphanumeric);
    let underscore = matches!(kind, Marker::Italic | Marker::Underline);
    Piece::Marker {
        kind,
        can_open: touches(after) && !(underscore && word(before)),
        can_close: touches(before) && !(underscore && word(after)),
        paired: false,
    }
}

/// `text` as a Markdown code span: a fence no run of backticks in the text equals, and one
/// space on each side where the reader would take one off or see the fence
/// grow.
pub fn fence_code(text: &str) -> String {
    let longest = text
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let fence = "`".repeat(longest + 1);
    let touches_fence = text.starts_with('`') || text.ends_with('`');
    let looks_padded = unpad_code(text) != text;
    let pad = if touches_fence || looks_padded {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{text}{pad}{fence}")
}

/// `[text](url)` starting at `open`, and the position after it. The text may
/// hold balanced brackets; the url is not empty and holds no space.
fn link_at(chars: &[char], open: usize) -> Option<(InlineText, usize)> {
    let close = closing_bracket(chars, open)?;
    if chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let url_start = close + 2;
    let url_len = chars
        .get(url_start..)?
        .iter()
        .position(|c| *c == ')' || c.is_whitespace())?;
    let url_end = url_start + url_len;
    if chars.get(url_end) != Some(&')') {
        return None;
    }
    let content: String = chars.get(open + 1..close)?.iter().collect();
    let url: String = chars.get(url_start..url_end)?.iter().collect();
    if content.is_empty() || url.is_empty() {
        return None;
    }
    let run = InlineText {
        content,
        styles: vec![InlineStyle::Link(url)],
    };
    Some((run, url_end + 1))
}

fn closing_bracket(chars: &[char], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (pos, ch) in chars.iter().enumerate().skip(open) {
        match ch {
            '[' => depth += 1,
            ']' if depth == 1 => return Some(pos),
            ']' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// `{name:text}` starting at `open`, and the position after it.
fn color_at(
    chars: &[char],
    open: usize,
    is_color: &impl Fn(&str) -> bool,
) -> Option<(InlineText, usize)> {
    let body = chars.get(open + 1..)?;
    let colon = body.iter().position(|c| matches!(c, ':' | '{' | '}'))?;
    if body.get(colon) != Some(&':') {
        return None;
    }
    let name: String = body.get(..colon)?.iter().collect();
    if !is_color(&name) {
        return None;
    }
    let text = body.get(colon + 1..)?;
    let text_len = text.iter().position(|c| *c == '}')?;
    let content: String = text.get(..text_len)?.iter().collect();
    if content.is_empty() {
        return None;
    }
    let run = InlineText {
        content,
        styles: vec![InlineStyle::Color(name)],
    };
    Some((run, open + colon + text_len + 3))
}

/// Matches each closing marker with the nearest opening one of its kind, and
/// returns the positions of the two halves of each pair.
fn pair_markers(pieces: &mut [Piece]) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    for wanted in Marker::ALL {
        let mut opening: Option<usize> = None;
        for pos in 0..pieces.len() {
            let (can_open, can_close) = match &pieces[pos] {
                Piece::Marker {
                    kind,
                    can_open,
                    can_close,
                    ..
                } if *kind == wanted => (*can_open, *can_close),
                _ => continue,
            };
            match opening {
                Some(start) if can_close => {
                    set_paired(pieces, start, true);
                    set_paired(pieces, pos, true);
                    pairs.push((start, pos));
                    opening = None;
                }
                _ if can_open => opening = Some(pos),
                _ => {}
            }
        }
    }
    pairs
}

fn set_paired(pieces: &mut [Piece], pos: usize, value: bool) {
    if let Some(Piece::Marker { paired, .. }) = pieces.get_mut(pos) {
        *paired = value;
    }
}

/// A pair around nothing styles nothing, and would only make its own
/// characters vanish (`____`, a blank to fill in): both halves are text.
/// Shortest first, so that a pair released inside another counts as its text.
fn release_empty_pairs(pieces: &mut [Piece], mut pairs: Vec<(usize, usize)>) {
    pairs.sort_by_key(|(start, end)| end - start);
    for (start, end) in pairs {
        let empty = pieces[start + 1..end]
            .iter()
            .all(|p| matches!(p, Piece::Marker { paired: true, .. }));
        if empty {
            set_paired(pieces, start, false);
            set_paired(pieces, end, false);
        }
    }
}

fn render(pieces: Vec<Piece>) -> Vec<InlineText> {
    let mut runs: Vec<InlineText> = Vec::new();
    let mut active: Vec<Marker> = Vec::new();
    // Whether the last run may still grow: a link or a colour is complete.
    let mut open_run = false;
    for piece in pieces {
        let text = match piece {
            Piece::Marker {
                kind, paired: true, ..
            } => {
                match active.iter().position(|m| *m == kind) {
                    Some(pos) => {
                        active.remove(pos);
                    }
                    None => active.push(kind),
                }
                continue;
            }
            Piece::Styled(run) => {
                let mut styles = styles_of(&active);
                styles.extend(run.styles);
                runs.push(InlineText { styles, ..run });
                open_run = false;
                continue;
            }
            Piece::Marker { kind, .. } => kind.literal().to_string(),
            Piece::Text(text) => text,
        };
        let styles = styles_of(&active);
        match runs.last_mut() {
            Some(last) if open_run && last.styles == styles => last.content.push_str(&text),
            _ => runs.push(InlineText {
                content: text,
                styles,
            }),
        }
        open_run = true;
    }
    runs
}

fn styles_of(active: &[Marker]) -> Vec<InlineStyle> {
    Marker::ALL
        .into_iter()
        .filter(|m| active.contains(m))
        .map(Marker::style)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InlineStyle, InlineText};

    fn text(content: &str) -> InlineText {
        InlineText {
            content: content.to_string(),
            styles: vec![],
        }
    }
    fn bold(content: &str) -> InlineText {
        InlineText {
            content: content.to_string(),
            styles: vec![InlineStyle::Bold],
        }
    }
    fn italic(content: &str) -> InlineText {
        InlineText {
            content: content.to_string(),
            styles: vec![InlineStyle::Italic],
        }
    }
    fn underlined(content: &str) -> InlineText {
        InlineText {
            content: content.to_string(),
            styles: vec![InlineStyle::Underline],
        }
    }
    fn strikethrough(content: &str) -> InlineText {
        InlineText {
            content: content.to_string(),
            styles: vec![InlineStyle::Strikethrough],
        }
    }
    fn bold_italic(content: &str) -> InlineText {
        InlineText {
            content: content.to_string(),
            styles: vec![InlineStyle::Bold, InlineStyle::Italic],
        }
    }
    fn link(content: &str, url: &str) -> InlineText {
        InlineText {
            content: content.to_string(),
            styles: vec![InlineStyle::Link(url.to_string())],
        }
    }
    fn color(content: &str, c: &str) -> InlineText {
        InlineText {
            content: content.to_string(),
            styles: vec![InlineStyle::Color(c.to_string())],
        }
    }

    #[test]
    fn test_texte_simple() {
        assert_eq!(parse_inline("bonjour"), vec![text("bonjour")]);
    }

    #[test]
    fn test_gras() {
        assert_eq!(
            parse_inline("avant **gras** après"),
            vec![text("avant "), bold("gras"), text(" après")]
        );
    }

    #[test]
    fn test_italique() {
        assert_eq!(
            parse_inline("avant _italique_ après"),
            vec![text("avant "), italic("italique"), text(" après")]
        );
    }

    fn code(content: &str) -> InlineText {
        InlineText {
            content: content.to_string(),
            styles: vec![InlineStyle::Code],
        }
    }

    #[test]
    fn code_spans_hold_their_text_verbatim() {
        assert_eq!(
            parse_inline("run `a **b** _c_` now"),
            vec![text("run "), code("a **b** _c_"), text(" now")]
        );
        assert_eq!(parse_inline("`` a`b ``"), vec![code("a`b")]);
        assert_eq!(parse_inline("`` ` ``"), vec![code("`")]);
        assert_eq!(parse_inline("`  `"), vec![code("  ")]);
        assert_eq!(parse_inline("[`x`]"), vec![text("["), code("x"), text("]")]);
    }

    #[test]
    fn a_fenced_text_reads_back_as_itself() {
        for source in ["a", "a`b", "`", "``a", " a ", " ", "  ", "a ", "` a `"] {
            assert_eq!(parse_inline(&fence_code(source)), vec![code(source)]);
        }
    }

    #[test]
    fn an_unclosed_code_span_is_text() {
        assert_eq!(parse_inline("a `b"), vec![text("a `b")]);
        assert_eq!(parse_inline("``a`"), vec![text("``a`")]);
        assert_eq!(parse_inline("``"), vec![text("``")]);
    }

    #[test]
    fn markers_around_a_complete_span_add_to_it() {
        assert_eq!(
            parse_inline("**`x`**"),
            vec![InlineText {
                content: "x".into(),
                styles: vec![InlineStyle::Bold, InlineStyle::Code],
            }]
        );
    }

    #[test]
    fn test_souligne() {
        assert_eq!(
            parse_inline("avant __souligné__ après"),
            vec![text("avant "), underlined("souligné"), text(" après")]
        );
    }

    #[test]
    fn test_barre() {
        assert_eq!(
            parse_inline("avant ~~barré~~ après"),
            vec![text("avant "), strikethrough("barré"), text(" après")]
        );
    }

    #[test]
    fn test_couleur() {
        assert_eq!(
            parse_inline("{rouge:texte coloré}"),
            vec![color("texte coloré", "rouge")]
        );
    }

    #[test]
    fn test_couleur_avec_contexte() {
        assert_eq!(
            parse_inline("voir {bleu:ici} suite"),
            vec![text("voir "), color("ici", "bleu"), text(" suite")]
        );
    }

    #[test]
    fn test_accolade_sans_deux_points() {
        assert_eq!(parse_inline("{texte}"), vec![text("{texte}")]);
    }

    #[test]
    fn test_lien() {
        assert_eq!(
            parse_inline("[texte](https://example.com)"),
            vec![link("texte", "https://example.com")]
        );
    }

    #[test]
    fn test_lien_avec_contexte() {
        assert_eq!(
            parse_inline("voir [doc](https://doc.rs) ici"),
            vec![text("voir "), link("doc", "https://doc.rs"), text(" ici")]
        );
    }

    #[test]
    fn test_etoile_simple_litterale() {
        assert_eq!(parse_inline("a * b"), vec![text("a * b")]);
    }

    #[test]
    fn test_gras_italique() {
        assert_eq!(parse_inline("**_combiné_**"), vec![bold_italic("combiné")]);
    }

    #[test]
    fn single_tilde_is_literal_when_not_followed_by_another() {
        assert_eq!(parse_inline("a ~ b"), vec![text("a ~ b")]);
    }

    #[test]
    fn unclosed_color_brace_falls_back_to_literal_braces() {
        // `{red:hello}` is parsed as color, but `{red}` (no `:`) closes
        // back to literal braces — exercises the ColorName fallback path.
        assert_eq!(parse_inline("{red}"), vec![text("{red}")]);
    }

    // ── Nothing visible is lost (#543) ─────────────────────────────────────

    /// Each of these is not markup, or not complete: it comes out as typed.
    #[test]
    fn text_that_is_not_markup_survives_verbatim() {
        for input in [
            // Links
            "[a]",
            "[a] b",
            "Word [x] rest",
            "a [b",
            "a ] b",
            "[a](",
            "[a](b",
            "[a]()",
            "[](b)",
            "[a] (b)",
            "[a](see note 3)",
            "[[a]]",
            "[ ]",
            "[]",
            "[",
            "[a][b]",
            // Colours
            "{",
            "{a",
            "{a:b",
            "{red:}",
            "{:a}",
            "{}",
            "{10:30}",
            "{see Ps 3:15}",
            // Markers
            "**",
            "a ** b ** c",
            "**a",
            "a** b",
            "~~",
            "~~a",
            "_",
            "_a",
            "a_",
            "snake_case_name",
            "a__b__c",
            "Name: ____",
            "______ and ______",
            "****",
            "~~~~",
        ] {
            assert_eq!(parse_inline(input), vec![text(input)], "{input}");
        }
        assert_eq!(parse_inline(""), vec![]);
    }

    #[test]
    fn markup_next_to_text_that_looks_like_it_still_works() {
        assert_eq!(
            parse_inline("[a] **b** [c](d) [e"),
            vec![
                text("[a] "),
                bold("b"),
                text(" "),
                link("c", "d"),
                text(" [e")
            ]
        );
        assert_eq!(parse_inline("[[a](b)"), vec![text("["), link("a", "b")]);
        assert_eq!(parse_inline("[a [1]](b)"), vec![link("a [1]", "b")]);
        assert_eq!(
            parse_inline("{x {red:b}"),
            vec![text("{x "), color("b", "red")]
        );
        assert_eq!(
            parse_inline("l'_a_, **[b]**"),
            vec![text("l'"), italic("a"), text(", "), bold("[b]")]
        );
        assert_eq!(parse_inline("**a **b**"), vec![text("**a "), bold("b")]);
    }

    #[test]
    fn a_caller_that_knows_its_colours_keeps_the_other_braces() {
        assert_eq!(
            parse_inline_with("{red:a} {note:b}", |name| name == "red"),
            vec![color("a", "red"), text(" {note:b}")]
        );
    }

    /// What the runs say was typed, minus the paired markers: a link and a
    /// colour are written back as they were read.
    fn written_back(runs: &[InlineText]) -> String {
        runs.iter()
            .map(|run| match run.styles.last() {
                Some(InlineStyle::Link(url)) => format!("[{}]({url})", run.content),
                Some(InlineStyle::Color(name)) => format!("{{{name}:{}}}", run.content),
                _ => run.content.clone(),
            })
            .collect()
    }

    fn count(text: &str, wanted: char) -> usize {
        text.chars().filter(|c| *c == wanted).count()
    }

    fn without_markers(text: &str) -> String {
        text.chars()
            .filter(|c| !matches!(c, '*' | '_' | '~'))
            .collect()
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(4096))]

        /// Every character typed is still there, in order. The only ones
        /// that may go are markers, in pairs, and only when a run carries
        /// the style they stand for.
        #[test]
        fn no_visible_character_is_ever_lost(
            pieces in proptest::collection::vec(
                proptest::sample::select(vec![
                    "a", "b", "é", "1", " ", "*", "**", "_", "__", "~", "~~", "[", "]", "(", ")",
                    "](", "{", "{red:", "}", ":",
                ]),
                0..24,
            )
        ) {
            let input = pieces.concat();
            let runs = parse_inline(&input);
            let written = written_back(&runs);
            proptest::prop_assert_eq!(without_markers(&written), without_markers(&input));

            let carries = |styles: &[InlineStyle]| {
                runs.iter().flat_map(|r| &r.styles).any(|s| styles.contains(s))
            };
            // A pair of `**` is four characters, a pair of `_` two.
            for (marker, pair, styles) in [
                ('*', 4, &[InlineStyle::Bold][..]),
                ('~', 4, &[InlineStyle::Strikethrough][..]),
                ('_', 2, &[InlineStyle::Italic, InlineStyle::Underline][..]),
            ] {
                let gone = count(&input, marker) - count(&written, marker);
                proptest::prop_assert_eq!(gone % pair, 0);
                proptest::prop_assert!(gone == 0 || carries(styles));
            }
            proptest::prop_assert!(runs.iter().all(|r| !r.content.is_empty()));
        }
    }
}
