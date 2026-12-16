//! The few Bases expressions Pinkha writes and reads back: view filters
//! (VAULT-FORMAT § 9.4) and the `Count` rollup formula (O11-B).
//!
//! ```text
//! note.Statut == "Lu"            note["Lu le"] == "2026-02-20"
//! note.Genres.contains("SF")     note.Statut.isEmpty()
//! !note.Auteur.isEmpty()         file.name == "Dune"
//! ```
//!
//! Anything else is not Pinkha's: it stays in the file as written.

use super::yaml::js_number;

/// What an expression points at.
#[derive(Debug, Clone, PartialEq)]
pub enum ExprTarget {
    /// A note property, by name.
    Note(String),
    /// `file.name`: the Title column.
    FileName,
}

/// A literal on the right of `==`.
#[derive(Debug, Clone, PartialEq)]
pub enum Literal {
    Str(String),
    Num(f64),
    Bool(bool),
    Null,
    List(Vec<Literal>),
}

/// A filter Pinkha can model (`FilterCondition`).
#[derive(Debug, Clone, PartialEq)]
pub enum FilterExpr {
    Equal(ExprTarget, Literal),
    Contains(ExprTarget, String),
    IsEmpty(ExprTarget),
    IsFilled(ExprTarget),
}

/// Names that a bare identifier cannot take in a Bases expression.
const RESERVED_IDENTIFIERS: [&str; 4] = ["file", "note", "formula", "this"];

/// True when `name` can follow `note.` (or stand bare) without brackets.
/// ASCII only: the expression grammar's handling of other letters is not
/// documented, and the bracket form is always valid.
fn is_plain_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `note.Name`, or `note["Name"]` when the name is not a plain identifier.
pub fn note_access(name: &str) -> String {
    if is_plain_identifier(name) {
        format!("note.{name}")
    } else {
        format!("note[{}]", string_literal(name))
    }
}

/// The `Count` rollup formula: `Auteur.length`, `note["Lu le"].length`.
pub fn count_formula(relation_name: &str) -> String {
    if is_plain_identifier(relation_name) && !RESERVED_IDENTIFIERS.contains(&relation_name) {
        format!("{relation_name}.length")
    } else {
        format!("{}.length", note_access(relation_name))
    }
}

/// `file.folder == "Lectures"`.
pub fn folder_filter(folder: &str) -> String {
    format!("file.folder == {}", string_literal(folder))
}

pub const EXT_FILTER: &str = "file.ext == \"md\"";

/// True for `file.folder == "<anything>"`.
pub fn is_folder_filter(expr: &str) -> bool {
    let mut p = Parser::new(expr);
    p.skip_ws();
    p.eat("file.folder")
        && {
            p.skip_ws();
            p.eat("==")
        }
        && {
            p.skip_ws();
            p.string().is_some()
        }
        && {
            p.skip_ws();
            p.at_end()
        }
}

pub fn write_filter(expr: &FilterExpr) -> String {
    let target = |t: &ExprTarget| match t {
        ExprTarget::Note(name) => note_access(name),
        ExprTarget::FileName => "file.name".to_string(),
    };
    match expr {
        FilterExpr::Equal(t, lit) => format!("{} == {}", target(t), write_literal(lit)),
        FilterExpr::Contains(t, s) => format!("{}.contains({})", target(t), string_literal(s)),
        FilterExpr::IsEmpty(t) => format!("{}.isEmpty()", target(t)),
        FilterExpr::IsFilled(t) => format!("!{}.isEmpty()", target(t)),
    }
}

fn write_literal(lit: &Literal) -> String {
    match lit {
        Literal::Str(s) => string_literal(s),
        Literal::Num(n) => js_number(*n),
        Literal::Bool(b) => b.to_string(),
        Literal::Null => "null".to_string(),
        Literal::List(items) => format!(
            "[{}]",
            items
                .iter()
                .map(write_literal)
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// A double-quoted string literal, escaped like JSON.
pub fn string_literal(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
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

/// Reads one of the filter shapes above; `None` for any other expression.
pub fn parse_filter(expr: &str) -> Option<FilterExpr> {
    let mut p = Parser::new(expr);
    p.skip_ws();
    let negated = p.eat("!");
    p.skip_ws();
    let target = p.target()?;
    p.skip_ws();
    let parsed = if p.eat(".isEmpty()") {
        if negated {
            FilterExpr::IsFilled(target)
        } else {
            FilterExpr::IsEmpty(target)
        }
    } else if negated {
        return None;
    } else if p.eat(".contains(") {
        p.skip_ws();
        let needle = p.string()?;
        p.skip_ws();
        if !p.eat(")") {
            return None;
        }
        FilterExpr::Contains(target, needle)
    } else if p.eat("==") {
        p.skip_ws();
        FilterExpr::Equal(target, p.literal()?)
    } else {
        return None;
    };
    p.skip_ws();
    p.at_end().then_some(parsed)
}

struct Parser<'a> {
    rest: &'a str,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        Self { rest: text }
    }

    fn at_end(&self) -> bool {
        self.rest.is_empty()
    }

    fn skip_ws(&mut self) {
        self.rest = self.rest.trim_start();
    }

    fn eat(&mut self, token: &str) -> bool {
        match self.rest.strip_prefix(token) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn identifier(&mut self) -> Option<String> {
        let end = self
            .rest
            .char_indices()
            .find(|(i, c)| {
                let ok = c.is_alphanumeric() || *c == '_' || *c == '$';
                !ok || (*i == 0 && c.is_numeric())
            })
            .map(|(i, _)| i)
            .unwrap_or(self.rest.len());
        if end == 0 {
            return None;
        }
        let (ident, rest) = self.rest.split_at(end);
        self.rest = rest;
        Some(ident.to_string())
    }

    fn target(&mut self) -> Option<ExprTarget> {
        if self.eat("note[") {
            self.skip_ws();
            let name = self.string()?;
            self.skip_ws();
            return self.eat("]").then_some(ExprTarget::Note(name));
        }
        if self.eat("note.") {
            return self.identifier().map(ExprTarget::Note);
        }
        let ident = self.identifier()?;
        if ident == "file" {
            return (self.eat(".name") && !self.continues_identifier())
                .then_some(ExprTarget::FileName);
        }
        if RESERVED_IDENTIFIERS.contains(&ident.as_str()) {
            return None;
        }
        Some(ExprTarget::Note(ident))
    }

    fn continues_identifier(&self) -> bool {
        self.rest
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$')
    }

    fn string(&mut self) -> Option<String> {
        let quote = self
            .rest
            .chars()
            .next()
            .filter(|c| *c == '"' || *c == '\'')?;
        let mut out = String::new();
        let mut chars = self.rest[1..].char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                c if c == quote => {
                    self.rest = &self.rest[1 + i + 1..];
                    return Some(out);
                }
                '\\' => {
                    let (_, escaped) = chars.next()?;
                    match escaped {
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => {
                            let hex: String = (0..4)
                                .filter_map(|_| chars.next().map(|(_, h)| h))
                                .collect();
                            let code = u32::from_str_radix(&hex, 16).ok()?;
                            out.push(char::from_u32(code)?);
                        }
                        other => out.push(other),
                    }
                }
                c => out.push(c),
            }
        }
        None
    }

    fn literal(&mut self) -> Option<Literal> {
        if self.rest.starts_with('"') || self.rest.starts_with('\'') {
            return self.string().map(Literal::Str);
        }
        if self.eat("[") {
            let mut items = Vec::new();
            self.skip_ws();
            if self.eat("]") {
                return Some(Literal::List(items));
            }
            loop {
                self.skip_ws();
                items.push(self.literal()?);
                self.skip_ws();
                if self.eat("]") {
                    return Some(Literal::List(items));
                }
                if !self.eat(",") {
                    return None;
                }
            }
        }
        for (word, lit) in [
            ("true", Literal::Bool(true)),
            ("false", Literal::Bool(false)),
            ("null", Literal::Null),
        ] {
            if self.rest.starts_with(word) {
                self.eat(word);
                return (!self.continues_identifier()).then_some(lit);
            }
        }
        let end = self
            .rest
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_digit() || "+-.eE".contains(*c)))
            .map(|(i, _)| i)
            .unwrap_or(self.rest.len());
        let number = self.rest[..end]
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())?;
        self.rest = &self.rest[end..];
        Some(Literal::Num(number))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(name: &str) -> ExprTarget {
        ExprTarget::Note(name.to_string())
    }

    #[test]
    fn reads_the_sample_filters() {
        assert_eq!(
            parse_filter("note.Statut == \"À lire\""),
            Some(FilterExpr::Equal(
                note("Statut"),
                Literal::Str("À lire".into())
            ))
        );
        assert_eq!(
            parse_filter("note.Genres.contains(\"SF\")"),
            Some(FilterExpr::Contains(note("Genres"), "SF".into()))
        );
        assert_eq!(
            parse_filter("!note.Auteur.isEmpty()"),
            Some(FilterExpr::IsFilled(note("Auteur")))
        );
        assert_eq!(
            parse_filter(" note[\"Lu le\"].isEmpty() "),
            Some(FilterExpr::IsEmpty(note("Lu le")))
        );
        assert_eq!(
            parse_filter("file.name == 'Dune'"),
            Some(FilterExpr::Equal(
                ExprTarget::FileName,
                Literal::Str("Dune".into())
            ))
        );
        assert_eq!(
            parse_filter("Pages == 412"),
            Some(FilterExpr::Equal(note("Pages"), Literal::Num(412.0)))
        );
        assert_eq!(
            parse_filter("note.Prêté == true"),
            Some(FilterExpr::Equal(note("Prêté"), Literal::Bool(true)))
        );
        assert_eq!(
            parse_filter("note.G == [\"a\", 'b' ,null, [] ]"),
            Some(FilterExpr::Equal(
                note("G"),
                Literal::List(vec![
                    Literal::Str("a".into()),
                    Literal::Str("b".into()),
                    Literal::Null,
                    Literal::List(vec![]),
                ])
            ))
        );
    }

    #[test]
    fn leaves_other_expressions_alone() {
        for expr in [
            "file.folder == \"Lectures\"",
            "file.hasTag(\"x\")",
            "file.namex == \"a\"",
            "formula.x == 1",
            "note.a > 3",
            "!note.a == 3",
            "note.a == 3 && note.b == 4",
            "note.a.contains(3)",
            "note.a == truth",
            "note.a == \"unterminated",
            "note[\"x\" == 1",
            "note.a == [1, 2",
            "note.a == [1 2]",
            "note.a == 1e999",
            "this == 1",
            "1abc == 2",
            "note.a.contains(\"x\"",
            "note.a == \"\\u00zz\"",
        ] {
            assert_eq!(parse_filter(expr), None, "{expr}");
        }
    }

    #[test]
    fn writes_what_it_reads() {
        let cases = [
            FilterExpr::Equal(note("Statut"), Literal::Str("Lu \"vraiment\"\n\\".into())),
            FilterExpr::Equal(note("Lu le"), Literal::Num(-1.5)),
            FilterExpr::Equal(note("x"), Literal::Null),
            FilterExpr::Equal(
                ExprTarget::FileName,
                Literal::List(vec![Literal::Bool(false), Literal::Str("\u{1}\t\r".into())]),
            ),
            FilterExpr::Contains(note("Résumé"), "sable".into()),
            FilterExpr::IsEmpty(note("file")),
            FilterExpr::IsFilled(note("_a1")),
        ];
        for expr in cases {
            let text = write_filter(&expr);
            assert_eq!(parse_filter(&text), Some(expr), "{text}");
        }
        assert_eq!(
            write_filter(&FilterExpr::IsFilled(note("Auteur"))),
            "!note.Auteur.isEmpty()"
        );
    }

    #[test]
    fn formulas_and_folder_filters() {
        assert_eq!(count_formula("Auteur"), "Auteur.length");
        assert_eq!(count_formula("Lu le"), "note[\"Lu le\"].length");
        assert_eq!(count_formula("file"), "note.file.length");
        assert_eq!(
            folder_filter("Lec\"tures"),
            "file.folder == \"Lec\\\"tures\""
        );
        assert!(is_folder_filter("file.folder == \"Lectures\""));
        assert!(is_folder_filter(" file.folder=='A/B' "));
        assert!(!is_folder_filter("file.folder == \"A\" || true"));
        assert!(!is_folder_filter(EXT_FILTER));
        assert_eq!(note_access("9lives"), "note[\"9lives\"]");
    }
}
