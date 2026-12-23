//! A strict whitelist sanitiser for the HTML a leaf carries as source: raw
//! inline runs (`<span style>`, `<kbd>`…) and raw blocks from Obsidian.
//!
//! Why not `ammonia`: its advisories (RUSTSEC-2021-0074, 2022-0003,
//! 2025-0071, 2026-0193, 2026-0213, 2026-0373, 2026-0533) are almost all
//! *mutation* XSS: the browser re-parses the serialised tree differently
//! from the sanitiser. This one never builds a tree to re-serialise. It
//! recognises a tiny grammar — a few tags, five attributes, five CSS
//! properties — emits each recognised token in a canonical form it writes
//! itself, and escapes every other byte as text. No raw-text element
//! (`script`, `style`, `textarea`, `title`…) and no foreign content
//! (`svg`, `math`) is ever allowed, so nothing can change parsing mode.
//!
//! What a browser could still "fix" — a `<p>` inside a `<span>`, a table
//! moved around — only moves elements; it cannot turn text into a tag.
//!
//! Unmatched tags (`<u>never closed`) come out as visible text, the way the
//! app shows raw source, so the output is always balanced.

use super::html::{push_attr, push_text};
use super::palette;

/// Where the fragment lands: inside a paragraph, or as a block of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flow {
    Inline,
    Block,
}

const INLINE_TAGS: [&str; 25] = [
    "a", "abbr", "b", "bdi", "bdo", "br", "cite", "code", "del", "em", "i", "ins", "kbd", "mark",
    "q", "s", "samp", "small", "span", "strong", "sub", "sup", "u", "var", "wbr",
];

const BLOCK_TAGS: [&str; 26] = [
    "blockquote",
    "caption",
    "dd",
    "details",
    "div",
    "dl",
    "dt",
    "figcaption",
    "figure",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "li",
    "ol",
    "p",
    "pre",
    "summary",
    "table",
    "tbody",
    "td",
    "th",
    "thead",
];

const MORE_BLOCK_TAGS: [&str; 3] = ["tfoot", "tr", "ul"];

const VOID_TAGS: [&str; 3] = ["br", "hr", "wbr"];

/// The CSS properties a `style` attribute may keep.
pub(crate) const STYLE_PROPERTIES: [&str; 5] = [
    "color",
    "background-color",
    "font-weight",
    "font-style",
    "text-decoration",
];

/// Functions a CSS value may call. Anything else (`url`, `expression`,
/// `image-set`, `attr`, `env`…) refuses the declaration.
const CSS_FUNCTIONS: [&str; 5] = ["rgb", "rgba", "hsl", "hsla", "var"];

const MAX_TAG_BYTES: usize = 2048;
const MAX_STYLE_VALUE_BYTES: usize = 120;

fn is_allowed(name: &str, flow: Flow) -> bool {
    INLINE_TAGS.contains(&name)
        || (flow == Flow::Block && (BLOCK_TAGS.contains(&name) || MORE_BLOCK_TAGS.contains(&name)))
}

#[derive(Debug)]
enum Token<'a> {
    Text(&'a str),
    Open {
        name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
        source: &'a str,
    },
    Close {
        name: String,
        source: &'a str,
    },
    Comment,
}

/// Cleans `fragment` into HTML that holds only whitelisted markup.
pub(crate) fn sanitize(fragment: &str, flow: Flow) -> String {
    let tokens = tokenize(fragment);
    let matched = match_tags(&tokens, flow);
    let mut out = String::with_capacity(fragment.len());
    for (token, keep) in tokens.iter().zip(matched) {
        match token {
            Token::Text(text) => push_source_text(&mut out, text),
            Token::Comment => {}
            Token::Open {
                name,
                attrs,
                source,
                ..
            } => {
                if keep {
                    push_open(&mut out, name, attrs);
                } else {
                    push_text(&mut out, source);
                }
            }
            Token::Close { name, source } => {
                if keep {
                    out.push_str("</");
                    out.push_str(name);
                    out.push('>');
                } else {
                    push_text(&mut out, source);
                }
            }
        }
    }
    out
}

// ── Tokenizer ────────────────────────────────────────────────────────────────

fn tokenize(input: &str) -> Vec<Token<'_>> {
    let bytes = input.as_bytes();
    let mut tokens = Vec::new();
    let mut text_start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some((token, end)) = read_tag(input, i)
        {
            if text_start < i {
                tokens.push(Token::Text(&input[text_start..i]));
            }
            tokens.push(token);
            i = end;
            text_start = end;
            continue;
        }
        i += 1;
    }
    if text_start < bytes.len() {
        tokens.push(Token::Text(&input[text_start..]));
    }
    tokens
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | b'\x0C')
}

fn skip_spaces(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && is_space(bytes[i]) {
        i += 1;
    }
    i
}

fn read_name(bytes: &[u8], start: usize) -> Option<usize> {
    if !bytes.get(start)?.is_ascii_alphabetic() {
        return None;
    }
    let mut i = start + 1;
    while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
        i += 1;
    }
    Some(i)
}

/// Reads one tag or comment starting at `<`; `None` when what follows is not
/// exactly a tag, in which case the `<` is text.
fn read_tag(input: &str, start: usize) -> Option<(Token<'_>, usize)> {
    let bytes = input.as_bytes();
    let rest = &input[start..];
    if let Some(body) = rest.strip_prefix("<!--") {
        let end = body.find("-->")?;
        return Some((Token::Comment, start + 4 + end + 3));
    }
    let limit = bytes.len().min(start + MAX_TAG_BYTES);
    let bytes = &bytes[..limit];
    if bytes.get(start + 1) == Some(&b'/') {
        let name_end = read_name(bytes, start + 2)?;
        let i = skip_spaces(bytes, name_end);
        if bytes.get(i) != Some(&b'>') {
            return None;
        }
        let name = input[start + 2..name_end].to_ascii_lowercase();
        return Some((
            Token::Close {
                name,
                source: &input[start..=i],
            },
            i + 1,
        ));
    }
    let name_end = read_name(bytes, start + 1)?;
    let name = input[start + 1..name_end].to_ascii_lowercase();
    let mut attrs: Vec<(String, String)> = Vec::new();
    let mut i = name_end;
    loop {
        let before = i;
        i = skip_spaces(bytes, i);
        match bytes.get(i)? {
            b'>' => {
                return Some((
                    Token::Open {
                        name,
                        attrs,
                        self_closing: false,
                        source: &input[start..=i],
                    },
                    i + 1,
                ));
            }
            b'/' if bytes.get(i + 1) == Some(&b'>') => {
                return Some((
                    Token::Open {
                        name,
                        attrs,
                        self_closing: true,
                        source: &input[start..i + 2],
                    },
                    i + 2,
                ));
            }
            _ => {}
        }
        // An attribute must be separated from what precedes it.
        if i == before {
            return None;
        }
        let attr_start = i;
        while i < bytes.len()
            && !is_space(bytes[i])
            && !matches!(bytes[i], b'/' | b'>' | b'=' | b'"' | b'\'' | b'<' | b'`')
            && bytes[i] >= 0x20
        {
            i += 1;
        }
        if i == attr_start {
            return None;
        }
        let attr_name = input[attr_start..i].to_ascii_lowercase();
        let after_name = skip_spaces(bytes, i);
        let mut value = String::new();
        if bytes.get(after_name) == Some(&b'=') {
            let value_start = skip_spaces(bytes, after_name + 1);
            match bytes.get(value_start)? {
                quote @ (b'"' | b'\'') => {
                    let close = bytes[value_start + 1..].iter().position(|b| b == quote)?;
                    value = input[value_start + 1..value_start + 1 + close].to_string();
                    i = value_start + 1 + close + 1;
                }
                _ => {
                    let mut j = value_start;
                    while j < bytes.len()
                        && !is_space(bytes[j])
                        && !matches!(bytes[j], b'"' | b'\'' | b'=' | b'<' | b'>' | b'`')
                    {
                        j += 1;
                    }
                    if j == value_start {
                        return None;
                    }
                    value = input[value_start..j].to_string();
                    i = j;
                }
            }
        }
        // HTML keeps the first of two attributes with the same name.
        if !attrs.iter().any(|(n, _)| *n == attr_name) {
            attrs.push((attr_name, value));
        }
    }
}

// ── Matching ─────────────────────────────────────────────────────────────────

/// Which tokens survive as markup: allowed tags whose opening and closing
/// pair up properly. Everything else becomes text.
fn match_tags(tokens: &[Token<'_>], flow: Flow) -> Vec<bool> {
    let mut keep = vec![false; tokens.len()];
    let mut stack: Vec<(usize, &str)> = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        match token {
            Token::Text(_) | Token::Comment => keep[index] = true,
            Token::Open {
                name, self_closing, ..
            } => {
                if !is_allowed(name, flow) {
                    continue;
                }
                if VOID_TAGS.contains(&name.as_str()) {
                    keep[index] = true;
                } else if *self_closing {
                    // `<span/>` opens a span in HTML: refuse the ambiguity.
                } else if name == "a" && stack.iter().any(|(_, open)| *open == "a") {
                    // A link inside a link: the parser would split them.
                } else {
                    stack.push((index, name.as_str()));
                }
            }
            Token::Close { name, .. } => {
                if let Some(&(open_index, open_name)) = stack.last()
                    && open_name == name
                {
                    stack.pop();
                    keep[open_index] = true;
                    keep[index] = true;
                }
            }
        }
    }
    keep
}

// ── Emission ─────────────────────────────────────────────────────────────────

/// Source text between tags: kept character references stay (they decode to
/// text, never to markup); a bare `&` and any `>` are escaped.
fn push_source_text(out: &mut String, text: &str) {
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        push_text(out, &rest[..amp]);
        let after = &rest[amp..];
        match character_reference_len(after) {
            Some(len) => {
                out.push_str(&after[..len]);
                rest = &after[len..];
            }
            None => {
                out.push_str("&amp;");
                rest = &after[1..];
            }
        }
    }
    push_text(out, rest);
}

/// Length of `&name;`, `&#123;` or `&#x1F;` at the start of `s`.
fn character_reference_len(s: &str) -> Option<usize> {
    let body = s.strip_prefix('&')?;
    let end = body.find(';')?;
    let inner = &body[..end];
    let valid = if let Some(hex) = inner
        .strip_prefix("#x")
        .or_else(|| inner.strip_prefix("#X"))
    {
        (1..=6).contains(&hex.len()) && hex.chars().all(|c| c.is_ascii_hexdigit())
    } else if let Some(dec) = inner.strip_prefix('#') {
        (1..=7).contains(&dec.len()) && dec.chars().all(|c| c.is_ascii_digit())
    } else {
        (1..=31).contains(&inner.len())
            && inner.starts_with(|c: char| c.is_ascii_alphabetic())
            && inner.chars().all(|c| c.is_ascii_alphanumeric())
    };
    valid.then_some(end + 2)
}

fn push_open(out: &mut String, name: &str, attrs: &[(String, String)]) {
    out.push('<');
    out.push_str(name);
    let mut has_href = false;
    for (attr_name, raw) in attrs {
        let Some(value) = decode_attribute(raw) else {
            continue;
        };
        let Some(clean) = clean_attribute(name, attr_name, &value) else {
            continue;
        };
        has_href |= attr_name == "href";
        out.push(' ');
        out.push_str(attr_name);
        out.push_str("=\"");
        push_attr(out, &clean);
        out.push('"');
    }
    if has_href {
        out.push_str(" rel=\"noopener noreferrer\"");
    }
    out.push('>');
}

/// What the browser will see once it decodes character references. `None`
/// when a reference cannot be decoded with certainty: the attribute goes.
fn decode_attribute(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp..];
        let len = character_reference_len(after)?;
        let inner = &after[1..len - 1];
        let decoded = if let Some(hex) = inner
            .strip_prefix("#x")
            .or_else(|| inner.strip_prefix("#X"))
        {
            char::from_u32(u32::from_str_radix(hex, 16).ok()?)?
        } else if let Some(dec) = inner.strip_prefix('#') {
            char::from_u32(dec.parse().ok()?)?
        } else {
            match inner {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{A0}',
                _ => return None,
            }
        };
        out.push(decoded);
        rest = &after[len..];
    }
    out.push_str(rest);
    if out.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(out)
}

fn clean_attribute(tag: &str, name: &str, value: &str) -> Option<String> {
    match name {
        "href" if tag == "a" => is_safe_href(value).then(|| value.to_string()),
        "style" => clean_style(value),
        "class" => {
            let kept: Vec<&str> = value
                .split_ascii_whitespace()
                .filter(|class| palette::is_palette_class(class))
                .collect();
            (!kept.is_empty()).then(|| kept.join(" "))
        }
        "dir" => {
            let dir = value.trim().to_ascii_lowercase();
            matches!(dir.as_str(), "ltr" | "rtl" | "auto").then_some(dir)
        }
        "lang" => (!value.is_empty()
            && value.len() <= 35
            && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .then(|| value.to_string()),
        "colspan" | "rowspan" if tag == "td" || tag == "th" => is_small_number(value),
        "start" if tag == "ol" => is_small_number(value),
        "title" if tag == "abbr" => (value.chars().count() <= 200)
            .then(|| value.split_whitespace().collect::<Vec<_>>().join(" ")),
        _ => None,
    }
}

fn is_small_number(value: &str) -> Option<String> {
    (!value.is_empty() && value.len() <= 4 && value.chars().all(|c| c.is_ascii_digit()))
        .then(|| value.to_string())
}

/// A link that cannot run anything: `https:`, `http:`, `mailto:`, a path on
/// the same host, or a fragment. Whitespace and backslashes are refused
/// outright — browsers strip the first and read the second as `/`, which is
/// how `java\tscript:` and `/\evil.example` slip past naive checks.
pub(crate) fn is_safe_href(url: &str) -> bool {
    if url.is_empty()
        || url.len() > 2048
        || url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    let after_scheme = ["https://", "http://", "mailto:"]
        .iter()
        .find_map(|scheme| lower.strip_prefix(scheme));
    if let Some(rest) = after_scheme {
        return !rest.is_empty() && !rest.starts_with('/');
    }
    let mut chars = url.chars();
    match chars.next() {
        Some('/') => chars.next().is_some_and(|c| c.is_ascii_alphanumeric()),
        Some('#') => {
            let rest = &url[1..];
            !rest.is_empty()
                && rest
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '^')
        }
        _ => false,
    }
}

/// Keeps the whitelisted declarations of a `style` attribute whose values
/// are made only of words, numbers, `#hex`, commas, and calls to
/// [`CSS_FUNCTIONS`] with plain arguments.
pub(crate) fn clean_style(style: &str) -> Option<String> {
    let mut kept = Vec::new();
    for declaration in style.split(';') {
        let Some((property, value)) = declaration.split_once(':') else {
            continue;
        };
        let property = property.trim().to_ascii_lowercase();
        if !STYLE_PROPERTIES.contains(&property.as_str()) {
            continue;
        }
        let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
        if is_plain_css_value(&value) {
            kept.push(format!("{property}: {value}"));
        }
    }
    (!kept.is_empty()).then(|| kept.join("; "))
}

fn is_plain_css_value(value: &str) -> bool {
    if value.is_empty() || value.len() > MAX_STYLE_VALUE_BYTES {
        return false;
    }
    let bytes = value.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_alphabetic() || b == b'-' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
                i += 1;
            }
            let word = value[start..i].to_ascii_lowercase();
            if bytes.get(i) == Some(&b'(') {
                if !CSS_FUNCTIONS.contains(&word.as_str()) {
                    return false;
                }
                let Some(close) = value[i + 1..].find(')') else {
                    return false;
                };
                let arguments = &value[i + 1..i + 1 + close];
                let plain = if word == "var" {
                    arguments.strip_prefix("--").is_some_and(|name| {
                        !name.is_empty()
                            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                    })
                } else {
                    arguments
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || " .,%/+-".contains(c))
                };
                if !plain {
                    return false;
                }
                i += 1 + close + 1;
            }
        } else if b.is_ascii_digit() || matches!(b, b'.' | b'%' | b'#' | b',' | b' ') {
            i += 1;
        } else {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inline(s: &str) -> String {
        sanitize(s, Flow::Inline)
    }

    #[test]
    fn whitelisted_markup_comes_out_canonical() {
        assert_eq!(
            inline("<SPAN Style='color : var(--color-red)'>x</SPAN>"),
            "<span style=\"color: var(--color-red)\">x</span>"
        );
        assert_eq!(inline("a<br>b<br/>c"), "a<br>b<br>c");
        assert_eq!(
            inline("<a href=\"https://ex.org/?a=1&amp;b=2\">l</a>"),
            "<a href=\"https://ex.org/?a=1&amp;b=2\" rel=\"noopener noreferrer\">l</a>"
        );
    }

    #[test]
    fn unmatched_and_unknown_tags_become_text() {
        assert_eq!(inline("<u>never closed"), "&lt;u&gt;never closed");
        assert_eq!(inline("x</b>"), "x&lt;/b&gt;");
        assert_eq!(inline("<b><i></b></i>"), "&lt;b&gt;<i>&lt;/b&gt;</i>");
        assert_eq!(inline("<blink>x</blink>"), "&lt;blink&gt;x&lt;/blink&gt;");
        assert_eq!(inline("<span/>"), "&lt;span/&gt;");
        assert_eq!(inline("a < b > c"), "a &lt; b &gt; c");
    }

    #[test]
    fn block_tags_only_in_block_flow() {
        assert_eq!(inline("<p>x</p>"), "&lt;p&gt;x&lt;/p&gt;");
        assert_eq!(sanitize("<p>x</p>", Flow::Block), "<p>x</p>");
        assert_eq!(
            sanitize("<table><tr><td colspan=2>x</td></tr></table>", Flow::Block),
            "<table><tr><td colspan=\"2\">x</td></tr></table>"
        );
    }

    #[test]
    fn comments_vanish_and_entities_stay_text() {
        assert_eq!(inline("a<!-- <script> -->b"), "ab");
        assert_eq!(
            inline("&copy; &#169; &#xA9; & &bogus"),
            "&copy; &#169; &#xA9; &amp; &amp;bogus"
        );
    }

    #[test]
    fn attributes_are_whitelisted_one_by_one() {
        assert_eq!(
            inline("<span onclick=\"x()\" class=\"c-red evil\" dir=rtl lang=he id=x>t</span>"),
            "<span class=\"c-red\" dir=\"rtl\" lang=\"he\">t</span>"
        );
        assert_eq!(inline("<b title=x>t</b>"), "<b>t</b>");
        assert_eq!(
            inline("<abbr title=\"Hyper Text\">HTML</abbr>"),
            "<abbr title=\"Hyper Text\">HTML</abbr>"
        );
    }

    #[test]
    fn hrefs_keep_only_safe_schemes() {
        for good in [
            "https://ontbible.com/fr/lire/x",
            "http://example.org",
            "mailto:a@b.c",
            "/k3v7q2mzx4a6ndt5ry2hwe7bpu",
            "#^abc",
        ] {
            assert!(is_safe_href(good), "{good}");
        }
        for bad in [
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            "java\tscript:alert(1)",
            " javascript:alert(1)",
            "data:text/html,<script>",
            "vbscript:x",
            "//evil.example",
            "/\\evil.example",
            "https:///evil",
            "pinkha://leaf/x",
            "",
            "#",
            "relative/path",
        ] {
            assert!(!is_safe_href(bad), "{bad:?}");
        }
    }

    #[test]
    fn styles_keep_five_properties_with_plain_values() {
        assert_eq!(
            clean_style(
                "color: #a2845e; background-color: rgb(1, 2, 3); position: fixed; font-weight: bold"
            ),
            Some("color: #a2845e; background-color: rgb(1, 2, 3); font-weight: bold".into())
        );
        assert_eq!(
            clean_style("text-decoration: underline dotted"),
            Some("text-decoration: underline dotted".into())
        );
        for bad in [
            "color: expression(alert(1))",
            "background-color: url(https://x/y.png)",
            "background-color: URL(x)",
            "color: red; behavior: url(x.htc)",
            "color: red\\;",
            "color: var(--x, url(y))",
            "color: \"red\"",
            "color: red !important",
            "color: hsl(1deg, calc(1), 2)",
            "color: image-set(x)",
            "color: /* */ red",
        ] {
            let cleaned = clean_style(bad).unwrap_or_default().to_ascii_lowercase();
            for forbidden in [
                "url",
                "expression",
                "image-set",
                "calc",
                "\\",
                "\"",
                "!",
                "/*",
            ] {
                assert!(!cleaned.contains(forbidden), "{bad} → {cleaned}");
            }
        }
        assert_eq!(
            clean_style("color: hsl(120deg 50% 40%)"),
            Some("color: hsl(120deg 50% 40%)".into())
        );
    }

    #[test]
    fn encoded_attributes_are_judged_decoded() {
        assert_eq!(
            inline("<a href=\"jav&#x61;script:alert(1)\">x</a>"),
            "<a>x</a>"
        );
        assert_eq!(
            inline("<a href=\"&#104;ttps://ok.example\">x</a>"),
            "<a href=\"https://ok.example\" rel=\"noopener noreferrer\">x</a>"
        );
        assert_eq!(inline("<a href=\"x&unknown;y\">x</a>"), "<a>x</a>");
    }

    #[test]
    fn malformed_tags_are_text() {
        assert_eq!(
            inline("<span style=\"color:red>x"),
            "&lt;span style=\"color:red&gt;x"
        );
        assert_eq!(
            inline("<span\"x\">t</span>"),
            "&lt;span\"x\"&gt;t&lt;/span&gt;"
        );
        assert_eq!(inline("<1>"), "&lt;1&gt;");
        assert_eq!(inline("<!-- open"), "&lt;!-- open");
        assert_eq!(inline("<a href=x/>"), "&lt;a href=x/&gt;");
    }
}
