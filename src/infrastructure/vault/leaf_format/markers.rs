//! Pinkha markers: HTML comments that carry what Markdown cannot say
//! (`VAULT-FORMAT.md` § 6.6). Invisible in Obsidian, on GitHub, everywhere
//! Markdown is rendered.
//!
//! ```text
//! marker    = "<!-- pinkha:" directive *( " " attribute ) " -->"
//! attribute = name "=\"" value "\""      ; value escaped: &quot; &amp; &lt; &gt;
//! ```

use super::BLANKS;

const OPEN: &str = "<!-- pinkha:";
const CLOSE: &str = " -->";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    pub directive: String,
    pub attributes: Vec<(String, String)>,
}

impl Marker {
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// A marker that fills the whole line (blanks around it allowed).
pub fn parse_marker(line: &str) -> Option<Marker> {
    let body = line
        .trim_matches(BLANKS)
        .strip_prefix(OPEN)?
        .strip_suffix(CLOSE)?;
    let (directive, mut rest) = body.split_once(' ').unwrap_or((body, ""));
    if directive.is_empty() || directive.contains(['"', '<', '>']) {
        return None;
    }
    let mut attributes = Vec::new();
    while !rest.is_empty() {
        let (name, after) = rest.split_once("=\"")?;
        if name.is_empty() || name.contains([' ', '"']) {
            return None;
        }
        let (value, after) = after.split_once('"')?;
        attributes.push((name.to_string(), unescape(value)));
        rest = match after.strip_prefix(' ') {
            Some(next) if !next.is_empty() => next,
            None if after.is_empty() => "",
            _ => return None,
        };
    }
    Some(Marker {
        directive: directive.to_string(),
        attributes,
    })
}

/// True for any line that starts like a Pinkha marker, known or not.
pub fn looks_like_marker(line: &str) -> bool {
    line.trim_start_matches(BLANKS).starts_with(OPEN)
}

pub fn write_marker(directive: &str, attributes: &[(&str, &str)]) -> String {
    let mut out = format!("{OPEN}{directive}");
    for (name, value) in attributes {
        out.push(' ');
        out.push_str(name);
        out.push_str("=\"");
        out.push_str(&escape(value));
        out.push('"');
    }
    out.push_str(CLOSE);
    out
}

/// Splits a `pinkha:block` marker off the end of a list item's line:
/// `- an item <!-- pinkha:block color="red" -->`.
pub fn split_trailing_block_marker(line: &str) -> (&str, Option<Marker>) {
    if !line.ends_with(CLOSE) {
        return (line, None);
    }
    let Some(start) = line.rfind(&format!(" {OPEN}block")) else {
        return (line, None);
    };
    match parse_marker(&line[start + 1..]) {
        Some(marker) if marker.directive == "block" => (&line[..start], Some(marker)),
        _ => (line, None),
    }
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn unescape(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_round_trip_with_escaped_values() {
        let line = write_marker("embed", &[("url", "a \"b\" & <c> -->")]);
        assert_eq!(
            line,
            "<!-- pinkha:embed url=\"a &quot;b&quot; &amp; &lt;c&gt; --&gt;\" -->"
        );
        let marker = parse_marker(&line).expect("marker");
        assert_eq!(marker.directive, "embed");
        assert_eq!(marker.attribute("url"), Some("a \"b\" & <c> -->"));
        assert_eq!(marker.attribute("other"), None);
    }

    #[test]
    fn bare_directives_and_malformed_markers() {
        let marker = parse_marker("<!-- pinkha:breadcrumb -->").expect("marker");
        assert!(marker.attributes.is_empty());
        assert!(parse_marker("<!-- pinkha: -->").is_none());
        assert!(parse_marker("<!-- pinkha:block color=red -->").is_none());
        assert!(parse_marker("<!-- pinkha:block color=\"red\"  -->").is_none());
        assert!(parse_marker("<!-- pinkha:block color=\"red\"x -->").is_none());
        assert!(parse_marker("<!-- other -->").is_none());
        assert!(looks_like_marker("  <!-- pinkha:future x=\"1\" -->"));
    }

    #[test]
    fn a_trailing_block_marker_splits_off_a_list_line() {
        let (text, marker) = split_trailing_block_marker(
            "deuxième élément <!-- pinkha:block background=\"yellow\" -->",
        );
        assert_eq!(text, "deuxième élément");
        assert_eq!(
            marker.and_then(|m| m.attribute("background").map(str::to_string)),
            Some("yellow".to_string())
        );
        assert_eq!(split_trailing_block_marker("plain").1, None);
        assert_eq!(
            split_trailing_block_marker("x <!-- pinkha:children -->").1,
            None
        );
    }
}
