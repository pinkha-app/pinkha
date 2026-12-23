//! Escaping. Every byte of user text reaches the page through one of these
//! two functions, or through the sanitiser, which ends in them too.

/// Control characters have no business in a page: the HTML parser turns some
/// into errors and others into U+FFFD. Tab and line feed are text.
fn is_dropped_control(c: char) -> bool {
    (c.is_control() && c != '\t' && c != '\n') || c == '\u{FEFF}'
}

/// Text between tags: `&`, `<` and `>` escaped.
pub(crate) fn push_text(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c if is_dropped_control(c) => {}
            c => out.push(c),
        }
    }
}

/// Text with its line breaks as `<br>`: a Shift+Return inside a block.
pub(crate) fn push_text_with_breaks(out: &mut String, text: &str) {
    let mut lines = text.split('\n');
    if let Some(first) = lines.next() {
        push_text(out, first);
    }
    for line in lines {
        out.push_str("<br>");
        push_text(out, line);
    }
}

/// A double-quoted attribute value: quotes escaped as well.
pub(crate) fn push_attr(out: &mut String, value: &str) {
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if is_dropped_control(c) || c == '\n' || c == '\t' => out.push(' '),
            c => out.push(c),
        }
    }
}

pub(crate) fn text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    push_text(&mut out, value);
    out
}

pub(crate) fn attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    push_attr(&mut out, value);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_characters_never_survive_as_markup() {
        assert_eq!(text("<b>&amp;</b>"), "&lt;b&gt;&amp;amp;&lt;/b&gt;");
        assert_eq!(attr("\"' onload=x"), "&quot;&#39; onload=x");
        assert_eq!(text("a\u{0}b\u{7}c\u{FEFF}"), "abc");
    }

    #[test]
    fn line_breaks_become_br() {
        let mut out = String::new();
        push_text_with_breaks(&mut out, "one\ntwo <3");
        assert_eq!(out, "one<br>two &lt;3");
    }
}
