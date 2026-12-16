//! A small ordered YAML tree, its loader, and an emitter that writes the
//! exact form Obsidian writes.
//!
//! Obsidian saves a `.base` with `stringifyYaml(value)`, which is the `yaml`
//! npm package (eemeli/yaml v2) called with
//! `{ nullStr: "", lineWidth: 0, aliasDuplicateObjects: false }` on a plain
//! JavaScript object. Read from Obsidian's own bundle on 2026-12-16. The rules
//! this emitter reproduces:
//!
//! - block style, two-space indent, sequences indented under their key;
//! - a string is written plain unless plain would change it: then double
//!   quotes, or single quotes when the string holds `"` but no `'`;
//! - a string is quoted when the YAML 1.2 core schema would read it as
//!   something else (`true`, `12`, `1.5`, `null`, `~`, `.inf`…);
//! - a multi-line string becomes a literal block (`|`, `|-`, `|+`);
//! - `null` is written as nothing (`key:`), and no line is ever folded;
//! - numbers follow JavaScript's `String(number)`;
//! - mapping keys that are array indices (`"0"`, `"12"`) come first, in
//!   numeric order, as in any JavaScript object.
//!
//! TEMPORARY: a sibling module is writing the vault's shared YAML emitter.
//! The two must be merged into one once both have landed (see the PR).

use yaml_rust2::{Yaml, YamlLoader};

use super::error::VaultFormatError;

/// An ordered YAML value. Mappings keep their key order; keys are strings,
/// as in the JavaScript objects Obsidian round-trips them through.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Seq(Vec<Node>),
    Map(Vec<(String, Node)>),
}

impl Node {
    pub fn str(value: impl Into<String>) -> Self {
        Node::Str(value.into())
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Node::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_map(&self) -> Option<&[(String, Node)]> {
        match self {
            Node::Map(entries) => Some(entries),
            _ => None,
        }
    }

    pub fn as_seq(&self) -> Option<&[Node]> {
        match self {
            Node::Seq(items) => Some(items),
            _ => None,
        }
    }

    /// The value of `key` when this node is a mapping.
    pub fn get(&self, key: &str) -> Option<&Node> {
        self.as_map()
            .and_then(|entries| entries.iter().find(|(k, _)| k == key).map(|(_, v)| v))
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Node::as_str)
    }

    /// A scalar rendered as text, the way JavaScript's `String(value)` would.
    pub fn scalar_text(&self) -> Option<String> {
        match self {
            Node::Str(s) => Some(s.clone()),
            Node::Int(i) => Some(i.to_string()),
            Node::Float(f) => Some(js_number(*f)),
            Node::Bool(b) => Some(b.to_string()),
            Node::Null | Node::Seq(_) | Node::Map(_) => None,
        }
    }
}

/// Sets `key` in an ordered mapping: replaced in place when present,
/// appended otherwise.
pub fn map_set(entries: &mut Vec<(String, Node)>, key: &str, value: Node) {
    match entries.iter_mut().find(|(k, _)| k == key) {
        Some(slot) => slot.1 = value,
        None => entries.push((key.to_string(), value)),
    }
}

pub fn map_remove(entries: &mut Vec<(String, Node)>, key: &str) {
    entries.retain(|(k, _)| k != key);
}

/// Parses one YAML document. An empty document is an empty mapping.
pub fn load(text: &str) -> Result<Node, VaultFormatError> {
    let docs = YamlLoader::load_from_str(text)
        .map_err(|e| VaultFormatError::InvalidYaml(e.to_string()))?;
    Ok(docs.first().map(from_yaml).unwrap_or(Node::Map(vec![])))
}

/// Converts a `yaml-rust2` value into the ordered tree.
pub fn from_yaml(value: &Yaml) -> Node {
    match value {
        Yaml::Real(text) => Node::Float(value.as_f64().unwrap_or_else(|| {
            // `as_f64` only fails on text that was not a float to begin with.
            text.parse().unwrap_or(f64::NAN)
        })),
        Yaml::Integer(i) => Node::Int(*i),
        Yaml::String(s) => Node::Str(s.clone()),
        Yaml::Boolean(b) => Node::Bool(*b),
        Yaml::Array(items) => Node::Seq(items.iter().map(from_yaml).collect()),
        Yaml::Hash(hash) => Node::Map(
            hash.iter()
                .map(|(k, v)| (yaml_key_text(k), from_yaml(v)))
                .collect(),
        ),
        Yaml::Null | Yaml::Alias(_) | Yaml::BadValue => Node::Null,
    }
}

/// The text of a mapping key, as JavaScript would turn it into a property name.
fn yaml_key_text(key: &Yaml) -> String {
    match key {
        Yaml::String(s) | Yaml::Real(s) => s.clone(),
        Yaml::Integer(i) => i.to_string(),
        Yaml::Boolean(b) => b.to_string(),
        _ => "null".to_string(),
    }
}

/// Converts back to a `yaml-rust2` value (for callers that speak its types).
pub fn to_yaml(node: &Node) -> Yaml {
    match node {
        Node::Null => Yaml::Null,
        Node::Bool(b) => Yaml::Boolean(*b),
        Node::Int(i) => Yaml::Integer(*i),
        Node::Float(f) => Yaml::Real(js_number(*f)),
        Node::Str(s) => Yaml::String(s.clone()),
        Node::Seq(items) => Yaml::Array(items.iter().map(to_yaml).collect()),
        Node::Map(entries) => Yaml::Hash(
            entries
                .iter()
                .map(|(k, v)| (Yaml::String(k.clone()), to_yaml(v)))
                .collect(),
        ),
    }
}

// ---------------------------------------------------------------------------
// Emitter
// ---------------------------------------------------------------------------

const INDENT_STEP: &str = "  ";

/// Writes a document in Obsidian's form. The root is a mapping; an empty
/// one is the empty string (Obsidian writes nothing for `{}`).
pub fn emit(root: &Node) -> String {
    match root {
        Node::Map(entries) if entries.is_empty() => String::new(),
        Node::Map(entries) => {
            let mut out = map_body(entries, "", true);
            out.push('\n');
            out
        }
        other => {
            let mut out = value_inline(other, "");
            out.push('\n');
            out
        }
    }
}

/// The lines of a mapping. The first line carries no indent (the caller
/// places it); the following ones start with `indent`.
fn map_body(entries: &[(String, Node)], indent: &str, top_level: bool) -> String {
    let child = format!("{indent}{INDENT_STEP}");
    js_key_order(entries)
        .into_iter()
        .map(|(key, value)| {
            let key = scalar_key(key, top_level);
            match value {
                Node::Map(sub) if !sub.is_empty() => {
                    format!("{key}:\n{child}{}", map_body(sub, &child, false))
                }
                Node::Seq(items) if !items.is_empty() => {
                    format!("{key}:\n{child}{}", seq_body(items, &child))
                }
                Node::Null => format!("{key}:"),
                other => format!("{key}: {}", value_inline(other, &child)),
            }
        })
        .collect::<Vec<_>>()
        .join(&format!("\n{indent}"))
}

fn seq_body(items: &[Node], indent: &str) -> String {
    let child = format!("{indent}{INDENT_STEP}");
    items
        .iter()
        .map(|item| match item {
            Node::Map(sub) if !sub.is_empty() => format!("- {}", map_body(sub, &child, false)),
            Node::Seq(sub) if !sub.is_empty() => format!("- {}", seq_body(sub, &child)),
            Node::Null => "-".to_string(),
            other => format!("- {}", value_inline(other, &child)),
        })
        .collect::<Vec<_>>()
        .join(&format!("\n{indent}"))
}

/// A value that fits after `key: ` or `- `. `block_indent` is the indent of
/// the lines of a literal block, should the value need one.
fn value_inline(node: &Node, block_indent: &str) -> String {
    match node {
        Node::Null => String::new(),
        Node::Bool(b) => b.to_string(),
        Node::Int(i) => i.to_string(),
        Node::Float(f) => js_number(*f),
        Node::Str(s) => scalar_value(s, block_indent),
        Node::Seq(_) => "[]".to_string(),
        Node::Map(_) => "{}".to_string(),
    }
}

/// JavaScript object key order: array-index keys first, ascending, then the
/// other keys in insertion order.
fn js_key_order(entries: &[(String, Node)]) -> Vec<(&String, &Node)> {
    let mut indices: Vec<(u32, &String, &Node)> = entries
        .iter()
        .filter_map(|(k, v)| array_index(k).map(|i| (i, k, v)))
        .collect();
    indices.sort_by_key(|(i, _, _)| *i);
    indices
        .into_iter()
        .map(|(_, k, v)| (k, v))
        .chain(
            entries
                .iter()
                .filter(|(k, _)| array_index(k).is_none())
                .map(|(k, v)| (k, v)),
        )
        .collect()
}

fn array_index(key: &str) -> Option<u32> {
    let canonical =
        key == "0" || (!key.starts_with('0') && key.bytes().all(|b| b.is_ascii_digit()));
    if !canonical || key.is_empty() {
        return None;
    }
    key.parse::<u32>().ok().filter(|i| *i != u32::MAX)
}

/// A nested mapping key, plain when YAML allows it.
pub fn emit_key(key: &str) -> String {
    scalar_key(key, false)
}

/// True when a value cannot be written plain.
pub fn needs_quotes(value: &str) -> bool {
    scalar_value(value, "") != value
}

/// A string in double quotes on a single line (`\n` stays escaped).
pub fn double_quoted_line(value: &str) -> String {
    double_quoted(value, true, "")
}

/// A mapping key (an "implicit key" in the `yaml` package's terms).
fn scalar_key(key: &str, top_level: bool) -> String {
    if has_forced_double_quote_char(key)
        || key.is_empty()
        || key.contains('\n')
        || breaks_plain(key)
        || (top_level && looks_like_document_marker(key))
        || resolves_to_non_string(key)
    {
        return quoted(key, true, "");
    }
    key.to_string()
}

/// A mapping or sequence value.
fn scalar_value(value: &str, block_indent: &str) -> String {
    if has_forced_double_quote_char(value) {
        return double_quoted(value, false, block_indent);
    }
    if value.is_empty() {
        return quoted(value, false, block_indent);
    }
    if breaks_plain(value) {
        return if value.contains('\n') {
            literal_block(value, block_indent)
        } else {
            quoted(value, false, block_indent)
        };
    }
    if value.contains('\n') {
        return literal_block(value, block_indent);
    }
    if resolves_to_non_string(value) {
        return quoted(value, false, block_indent);
    }
    value.to_string()
}

/// Control characters force double quotes (`yaml`'s `stringifyString`).
fn has_forced_double_quote_char(s: &str) -> bool {
    s.chars().any(|c| {
        let c = c as u32;
        c <= 0x08 || (0x0b..=0x1f).contains(&c) || (0x7f..=0x9f).contains(&c)
    })
}

/// The `yaml` package's test for a string plain style would not keep:
/// `/^[\n\t ,[\]{}#&*!|>'"%@`]|^[?-]$|^[?-][ \t]|[\n:][ \t]|[ \t]\n|[\n\t ]#|[\n\t :]$/`.
fn breaks_plain(s: &str) -> bool {
    let chars: Vec<char> = s.chars().collect();
    let Some(&first) = chars.first() else {
        return true;
    };
    if "\n\t ,[]{}#&*!|>'\"%@`".contains(first) {
        return true;
    }
    if (first == '?' || first == '-')
        && (chars.len() == 1 || matches!(chars.get(1), Some(' ') | Some('\t')))
    {
        return true;
    }
    for pair in chars.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if (a == '\n' || a == ':') && (b == ' ' || b == '\t') {
            return true;
        }
        if (a == ' ' || a == '\t') && b == '\n' {
            return true;
        }
        if (a == '\n' || a == '\t' || a == ' ') && b == '#' {
            return true;
        }
    }
    matches!(
        chars.last(),
        Some('\n') | Some('\t') | Some(' ') | Some(':')
    )
}

/// `/^(%|---|\.\.\.)/m`: a line that would read as a directive or a document
/// boundary.
fn looks_like_document_marker(s: &str) -> bool {
    s.split('\n')
        .any(|line| line.starts_with('%') || line.starts_with("---") || line.starts_with("..."))
}

/// True when a plain scalar with this text would not read back as a string,
/// under the YAML 1.2 core schema (what Obsidian checks) or under
/// `yaml-rust2` (what Pinkha reads with).
pub fn resolves_to_non_string(s: &str) -> bool {
    core_schema_non_string(s) || !matches!(Yaml::from_str(s), Yaml::String(_))
}

fn core_schema_non_string(s: &str) -> bool {
    matches!(
        s,
        "" | "~"
            | "null"
            | "Null"
            | "NULL"
            | "true"
            | "True"
            | "TRUE"
            | "false"
            | "False"
            | "FALSE"
    ) || s == "<<"
        || is_core_int(s)
        || is_core_float(s)
}

fn is_core_int(s: &str) -> bool {
    let digits = |t: &str, radix: u32| !t.is_empty() && t.chars().all(|c| c.is_digit(radix));
    if let Some(rest) = s.strip_prefix("0o") {
        return digits(rest, 8);
    }
    if let Some(rest) = s.strip_prefix("0x") {
        return digits(rest, 16);
    }
    digits(s.strip_prefix(['-', '+']).unwrap_or(s), 10)
}

fn is_core_float(s: &str) -> bool {
    if matches!(
        s,
        ".inf"
            | ".Inf"
            | ".INF"
            | "+.inf"
            | "+.Inf"
            | "+.INF"
            | "-.inf"
            | "-.Inf"
            | "-.INF"
            | ".nan"
            | ".NaN"
            | ".NAN"
    ) {
        return true;
    }
    // `^[-+]?(?:\.[0-9]+|[0-9]+\.[0-9]*)$` and
    // `^[-+]?(?:\.[0-9]+|[0-9]+(?:\.[0-9]*)?)[eE][-+]?[0-9]+$`.
    let some_digits = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit());
    let any_digits = |t: &str| t.chars().all(|c| c.is_ascii_digit());
    let body = s.strip_prefix(['-', '+']).unwrap_or(s);
    let (mantissa, exponent) = match body.find(['e', 'E']) {
        Some(at) => (&body[..at], Some(&body[at + 1..])),
        None => (body, None),
    };
    let dotted = match mantissa.split_once('.') {
        Some((int, frac)) => {
            (int.is_empty() && some_digits(frac)) || (some_digits(int) && any_digits(frac))
        }
        None => false,
    };
    match exponent {
        None => dotted,
        Some(exp) => {
            (dotted || some_digits(mantissa))
                && some_digits(exp.strip_prefix(['-', '+']).unwrap_or(exp))
        }
    }
}

/// `yaml`'s `quotedString`: single quotes when the text holds `"` but no `'`,
/// double quotes otherwise.
fn quoted(s: &str, implicit_key: bool, indent: &str) -> String {
    let has_double = s.contains('"');
    let has_single = s.contains('\'');
    if has_double && !has_single {
        single_quoted(s, implicit_key, indent)
    } else {
        double_quoted(s, implicit_key, indent)
    }
}

fn single_quoted(s: &str, implicit_key: bool, indent: &str) -> String {
    let spaced_newline =
        s.contains(" \n") || s.contains("\t\n") || s.contains("\n ") || s.contains("\n\t");
    if (implicit_key && s.contains('\n')) || spaced_newline {
        return double_quoted(s, implicit_key, indent);
    }
    let indent = block_or_marker_indent(s, indent);
    let mut out = String::from("'");
    let escaped = s.replace('\'', "''");
    out.push_str(&after_newline_runs(&escaped, &format!("\n{indent}")));
    out.push('\'');
    out
}

/// `yaml`'s `doubleQuotedString`: JSON escaping, then YAML's short escapes;
/// a long string (40+ characters once escaped) breaks its `\n` into real
/// line breaks.
fn double_quoted(s: &str, implicit_key: bool, indent: &str) -> String {
    let json = json_string(s);
    let json: Vec<char> = json.chars().collect();
    let indent = block_or_marker_indent(s, indent);
    let mut out = String::new();
    let mut start = 0usize;
    let mut i = 0usize;
    let at = |k: usize| json.get(k).copied();
    while i < json.len() {
        let mut c = json[i];
        if c == ' ' && at(i + 1) == Some('\\') && at(i + 2) == Some('n') {
            out.extend(&json[start..i]);
            out.push_str("\\ ");
            i += 1;
            start = i;
            c = '\\';
        }
        if c == '\\' {
            match at(i + 1) {
                Some('u') => {
                    out.extend(&json[start..i]);
                    let code: String = json[i + 2..(i + 6).min(json.len())].iter().collect();
                    match code.as_str() {
                        "0000" => out.push_str("\\0"),
                        "0007" => out.push_str("\\a"),
                        "000b" => out.push_str("\\v"),
                        "001b" => out.push_str("\\e"),
                        _ if code.starts_with("00") => {
                            out.push_str("\\x");
                            out.push_str(&code[2..]);
                        }
                        _ => out.extend(&json[i..(i + 6).min(json.len())]),
                    }
                    i += 5;
                    start = i + 1;
                }
                Some('n') => {
                    if implicit_key || at(i + 2) == Some('"') || json.len() < 40 {
                        i += 1;
                    } else {
                        out.extend(&json[start..i]);
                        out.push_str("\n\n");
                        while at(i + 2) == Some('\\')
                            && at(i + 3) == Some('n')
                            && at(i + 4) != Some('"')
                        {
                            out.push('\n');
                            i += 2;
                        }
                        out.push_str(&indent);
                        if at(i + 2) == Some(' ') {
                            out.push('\\');
                        }
                        i += 1;
                        start = i + 1;
                    }
                }
                _ => i += 1,
            }
        }
        i += 1;
    }
    if start == 0 {
        json.iter().collect()
    } else {
        out.extend(&json[start.min(json.len())..]);
        out
    }
}

fn block_or_marker_indent(s: &str, indent: &str) -> String {
    if indent.is_empty() && looks_like_document_marker(s) {
        INDENT_STEP.to_string()
    } else {
        indent.to_string()
    }
}

/// `JSON.stringify` for a string.
fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Inserts `insert` after each run of newlines (JavaScript's
/// `s.replace(/\n+/g, "$&" + insert)`).
fn after_newline_runs(s: &str, insert: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' && chars.peek() != Some(&'\n') {
            out.push_str(insert);
        }
    }
    out
}

/// `yaml`'s `blockString` in literal mode (what `lineWidth: 0` selects).
fn literal_block(value: &str, indent: &str) -> String {
    let only_blank = value.chars().all(char::is_whitespace);
    let ends_indented = {
        let trimmed = value.trim_end_matches([' ', '\t']);
        trimmed.len() < value.len() && trimmed.ends_with('\n')
    };
    if only_blank || ends_indented {
        return quoted(value, false, indent);
    }
    let indent = block_or_marker_indent(value, indent);

    // Trailing whitespace decides the chomping indicator.
    let body_end = value.trim_end_matches(['\n', '\t', ' ']).len();
    let mut body = value[..body_end].to_string();
    let mut tail = value[body_end..].to_string();
    let chomp = match tail.find('\n') {
        None => "-",
        Some(first) if first != tail.len() - 1 => "+",
        Some(_) => "",
    };
    if !tail.is_empty() {
        if tail.ends_with('\n') {
            tail.pop();
        }
        tail = indent_inner_newline_runs(&tail, &indent);
    }

    // Leading blank lines are split off; a space among the leading blanks
    // asks for an explicit indentation indicator.
    let mut starts_with_space = false;
    let mut lead_end = 0;
    for (i, c) in body.char_indices() {
        match c {
            ' ' => starts_with_space = true,
            '\n' => lead_end = i + 1,
            _ => break,
        }
    }
    let lead = after_newline_runs(&body[..lead_end], &indent);
    body = body[lead_end..].to_string();

    let header = format!(
        "{}{chomp}",
        if starts_with_space {
            if indent.is_empty() { "1" } else { "2" }
        } else {
            ""
        }
    );
    format!(
        "|{header}\n{indent}{lead}{}{tail}",
        after_newline_runs(&body, &indent)
    )
}

/// `p.replace(/(^|(?<!\n))\n+(?!\n|$)/g, "$&" + indent)`: indents after the
/// newline runs of the trailing blank part that are followed by more text.
fn indent_inner_newline_runs(tail: &str, indent: &str) -> String {
    let chars: Vec<char> = tail.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\n' {
            let start = i;
            while i < chars.len() && chars[i] == '\n' {
                i += 1;
            }
            out.extend(&chars[start..i]);
            if i < chars.len() {
                out.push_str(indent);
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// JavaScript's `String(number)`.
pub fn js_number(f: f64) -> String {
    if f.is_nan() {
        return ".nan".to_string();
    }
    if f.is_infinite() {
        return if f < 0.0 { "-.inf" } else { ".inf" }.to_string();
    }
    if f == 0.0 {
        return "0".to_string();
    }
    let abs = f.abs();
    if (1e-6..1e21).contains(&abs) {
        return format!("{f}");
    }
    // Exponent form: Rust writes `1.5e21` / `1e-7`, JavaScript `1.5e+21`.
    let exp = format!("{f:e}");
    match exp.split_once('e') {
        Some((mantissa, power)) if !power.starts_with('-') => format!("{mantissa}e+{power}"),
        _ => exp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(s: &str) -> String {
        scalar_value(s, "  ")
    }

    #[test]
    fn plain_strings_stay_plain() {
        for s in [
            "Lectures",
            "cover.forest",
            "Nombre d'auteurs",
            "note.Statut == \"Lu\"",
            "if(note[\"Lu le\"], note[\"Lu le\"], note.created)",
            "2026-01-10T08:00:00Z",
            "📚",
            "a:b",
            "a#b",
            "-a",
            "---",
        ] {
            assert_eq!(value(s), s, "{s}");
        }
    }

    #[test]
    fn quoting_follows_obsidian() {
        assert_eq!(value("Essai : clé sort"), "\"Essai : clé sort\"");
        assert_eq!(
            value("!note.Auteur.isEmpty()"),
            "\"!note.Auteur.isEmpty()\""
        );
        assert_eq!(value("!note.Statut == \"Lu\""), "'!note.Statut == \"Lu\"'");
        assert_eq!(value("'a' \"b\" #"), "\"'a' \\\"b\\\" #\"");
        assert_eq!(value(""), "\"\"");
        assert_eq!(value("true"), "\"true\"");
        assert_eq!(value("Null"), "\"Null\"");
        assert_eq!(value("412"), "\"412\"");
        assert_eq!(value("1.5"), "\"1.5\"");
        assert_eq!(value("1e5"), "\"1e5\"");
        assert_eq!(value(".inf"), "\".inf\"");
        assert_eq!(value("0x1F"), "\"0x1F\"");
        assert_eq!(value("~"), "\"~\"");
        assert_eq!(value("trailing "), "\"trailing \"");
        assert_eq!(value("key:"), "\"key:\"");
        assert_eq!(value("- item"), "\"- item\"");
        assert_eq!(value("a #b"), "\"a #b\"");
        assert_eq!(value("bell\u{7}"), "\"bell\\a\"");
        assert_eq!(value("nul\u{0}x\u{1}"), "\"nul\\0x\\x01\"");
    }

    #[test]
    fn non_floats_stay_plain() {
        for s in ["1.2.3", ".", "1e", "e5", "1.0.0-beta", "v1", "12a"] {
            assert_eq!(value(s), s, "{s}");
        }
    }

    #[test]
    fn multi_line_strings_become_literal_blocks() {
        assert_eq!(value("a\nb"), "|-\n  a\n  b");
        assert_eq!(value("a\nb\n"), "|\n  a\n  b");
        assert_eq!(value("a\n\nb\n\n"), "|+\n  a\n\n  b\n");
        assert_eq!(value(" a\nb"), "|2-\n   a\n  b");
        assert_eq!(value("\n\na"), "|-\n  \n\n  a");
        // Ending with an indented line: quoted instead.
        assert_eq!(value("a\n "), "\"a\\n \"");
    }

    #[test]
    fn long_double_quoted_strings_break_their_newlines() {
        let s = "a fairly long line of text to pass forty chars\n ";
        assert_eq!(
            value(s),
            "\"a fairly long line of text to pass forty chars\n\n  \\ \""
        );
    }

    #[test]
    fn keys_quote_like_values_but_never_as_blocks() {
        assert_eq!(scalar_key("file.name", false), "file.name");
        assert_eq!(scalar_key("a: b", false), "\"a: b\"");
        assert_eq!(scalar_key("a\nb", false), "\"a\\nb\"");
        assert_eq!(scalar_key("---x", true), "\"---x\"");
        assert_eq!(scalar_key("---x", false), "---x");
        assert_eq!(scalar_key("12", false), "\"12\"");
    }

    #[test]
    fn numbers_follow_javascript() {
        assert_eq!(js_number(412.0), "412");
        assert_eq!(js_number(1.4), "1.4");
        assert_eq!(js_number(-0.0), "0");
        assert_eq!(js_number(1e21), "1e+21");
        assert_eq!(js_number(1.5e-7), "1.5e-7");
        assert_eq!(js_number(f64::INFINITY), ".inf");
        assert_eq!(js_number(f64::NEG_INFINITY), "-.inf");
        assert_eq!(js_number(f64::NAN), ".nan");
    }

    #[test]
    fn emits_nested_structures() {
        let doc = Node::Map(vec![
            ("b".into(), Node::Map(vec![("c".into(), Node::Int(1))])),
            ("10".into(), Node::Bool(true)),
            ("2".into(), Node::Null),
            (
                "list".into(),
                Node::Seq(vec![
                    Node::Map(vec![
                        ("x".into(), Node::str("y")),
                        ("z".into(), Node::Seq(vec![Node::str("w")])),
                    ]),
                    Node::Seq(vec![Node::Float(1.5), Node::Null]),
                    Node::Null,
                    Node::Seq(vec![]),
                    Node::Map(vec![]),
                ]),
            ),
            ("empty".into(), Node::Seq(vec![])),
        ]);
        assert_eq!(
            emit(&doc),
            "\"2\":\n\"10\": true\nb:\n  c: 1\nlist:\n  - x: y\n    z:\n      - w\n  - - 1.5\n    -\n  -\n  - []\n  - {}\nempty: []\n"
        );
        assert_eq!(emit(&Node::Map(vec![])), "");
        assert_eq!(emit(&Node::str("x")), "x\n");
    }

    #[test]
    fn emitted_text_loads_back() {
        let doc = Node::Map(vec![
            ("a".into(), Node::str("Essai : clé sort")),
            ("b".into(), Node::str("line\n  two\n")),
            ("c".into(), Node::str("'q' \"d\"")),
            ("d".into(), Node::Float(0.5)),
            ("e".into(), Node::str("x\u{1}y")),
        ]);
        assert_eq!(load(&emit(&doc)).ok(), Some(doc));
    }

    #[test]
    fn loads_and_converts_back() {
        let node = load("a: 1\nb: 1.5\nc: [x, true]\nd: ~\n1: k\n").unwrap_or(Node::Null);
        assert_eq!(node.get("a"), Some(&Node::Int(1)));
        assert_eq!(node.get("b"), Some(&Node::Float(1.5)));
        assert_eq!(node.get("d"), Some(&Node::Null));
        assert_eq!(node.get("1"), Some(&Node::str("k")));
        assert_eq!(from_yaml(&to_yaml(&node)), node);
        assert_eq!(
            node.get("c").and_then(Node::as_seq).map(<[Node]>::len),
            Some(2)
        );
        assert_eq!(load("").ok(), Some(Node::Map(vec![])));
        assert!(load("a: [").is_err());
        assert_eq!(Node::Int(3).scalar_text().as_deref(), Some("3"));
        assert_eq!(Node::Bool(true).scalar_text().as_deref(), Some("true"));
        assert_eq!(Node::Null.scalar_text(), None);
    }
}
