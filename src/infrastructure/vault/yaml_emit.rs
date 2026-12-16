//! A small, deterministic YAML writer in Obsidian's normalised form.
//!
//! Why our own and not a serializer crate: the vault must produce **the same
//! bytes** for the same value on every machine, and those bytes must be the
//! ones Obsidian itself writes when it saves a property — otherwise every
//! save on one side would be undone by the other, each time carried by
//! iCloud (`VAULT-FORMAT.md` §§ 15–17). The shapes the vault needs are few:
//! scalars, lists and plain mappings.
//!
//! The form:
//!
//! - a string is written **plain** (no quotes) when a YAML reader gives it
//!   back as that same string; otherwise in **double quotes**;
//! - lists are block lists indented by two spaces (`key:` then `  - item`);
//! - keys keep the order the caller gives: the order is the caller's
//!   contract, not this module's.
//!
//! Reading is not done here: `yaml-rust2` reads, this module only writes.

use yaml_rust2::Yaml;

/// A value to write. `Bare` is a scalar written exactly as given, for the
/// date-times the format writes unquoted on purpose (`2026-12-16T09:30`):
/// the caller guarantees it is safe.
#[derive(Debug, Clone, PartialEq)]
pub enum YamlValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Bare(String),
    Seq(Vec<YamlValue>),
    Map(Vec<(String, YamlValue)>),
}

/// One mapping entry (`key: value`), as complete lines, each ending in `\n`.
pub fn entry(key: &str, value: &YamlValue) -> String {
    let mut out = String::new();
    write_entry(&mut out, key, value, 0);
    out
}

/// A whole mapping, entries in the given order.
pub fn mapping(entries: &[(String, YamlValue)]) -> String {
    let mut out = String::new();
    for (key, value) in entries {
        write_entry(&mut out, key, value, 0);
    }
    out
}

fn write_entry(out: &mut String, key: &str, value: &YamlValue, indent: usize) {
    let pad = " ".repeat(indent);
    out.push_str(&pad);
    out.push_str(&scalar(key));
    out.push(':');
    match value {
        YamlValue::Seq(items) if !items.is_empty() => {
            out.push('\n');
            for item in items {
                write_item(out, item, indent + 2);
            }
        }
        YamlValue::Map(entries) if !entries.is_empty() => {
            out.push('\n');
            for (k, v) in entries {
                write_entry(out, k, v, indent + 2);
            }
        }
        YamlValue::Null => out.push('\n'),
        other => {
            out.push(' ');
            out.push_str(&inline_value(other));
            out.push('\n');
        }
    }
}

fn write_item(out: &mut String, item: &YamlValue, indent: usize) {
    let pad = " ".repeat(indent);
    match item {
        YamlValue::Map(entries) if !entries.is_empty() => {
            // The first entry shares the dash's line; the others align under it.
            let mut nested = String::new();
            for (k, v) in entries {
                write_entry(&mut nested, k, v, indent + 2);
            }
            out.push_str(&pad);
            out.push_str("- ");
            out.push_str(&nested[indent + 2..]);
        }
        YamlValue::Seq(items) if !items.is_empty() => {
            out.push_str(&pad);
            out.push_str("-\n");
            for nested in items {
                write_item(out, nested, indent + 2);
            }
        }
        YamlValue::Null => {
            out.push_str(&pad);
            out.push_str("-\n");
        }
        other => {
            out.push_str(&pad);
            out.push_str("- ");
            out.push_str(&inline_value(other));
            out.push('\n');
        }
    }
}

fn inline_value(value: &YamlValue) -> String {
    match value {
        YamlValue::Null => String::new(),
        YamlValue::Bool(b) => b.to_string(),
        YamlValue::Int(i) => i.to_string(),
        YamlValue::Float(f) => float(*f),
        YamlValue::Str(s) => scalar(s),
        YamlValue::Bare(s) => s.clone(),
        YamlValue::Seq(_) => "[]".to_string(),
        YamlValue::Map(_) => "{}".to_string(),
    }
}

/// The shortest decimal that reads back as the same `f64` (Rust's `{}`),
/// switching to an exponent outside the range where that stays short.
pub fn float(f: f64) -> String {
    if f.is_nan() {
        return ".nan".to_string();
    }
    if f.is_infinite() {
        return if f > 0.0 { ".inf" } else { "-.inf" }.to_string();
    }
    let magnitude = f.abs();
    if magnitude == 0.0 {
        // `-0` reads back as the integer 0: one spelling for both zeros.
        return "0".to_string();
    }
    if (1e-5..1e16).contains(&magnitude) {
        format!("{f}")
    } else {
        format!("{f:e}")
    }
}

/// Same rule as [`float`] for an `f32`: `1.1`, never `1.100000023841858`.
pub fn float32(f: f32) -> String {
    if !f.is_finite() {
        return float(f64::from(f));
    }
    let magnitude = f.abs();
    if magnitude == 0.0 {
        // `-0` reads back as the integer 0: one spelling for both zeros.
        return "0".to_string();
    }
    if (1e-5..1e16).contains(&magnitude) {
        format!("{f}")
    } else {
        format!("{f:e}")
    }
}

/// A string as a YAML scalar: plain when that is safe, double-quoted otherwise.
pub fn scalar(s: &str) -> String {
    if needs_quotes(s) {
        double_quoted(s)
    } else {
        s.to_string()
    }
}

/// True when a plain scalar would not read back as this exact string —
/// because of YAML syntax (`: `, a leading `[`…), or because a reader would
/// type it (`true`, `1.0`, `null`, a date). Deliberately conservative: the
/// YAML 1.1 words (`yes`, `on`…) and dates are quoted too, since other tools
/// reading the vault may still follow 1.1.
pub fn needs_quotes(s: &str) -> bool {
    let Some(first) = s.chars().next() else {
        return true;
    };
    if "-?:,[]{}#&*!|>'\"%@`".contains(first) {
        return true;
    }
    if first.is_whitespace() || s.chars().next_back().is_some_and(char::is_whitespace) {
        return true;
    }
    if s.chars()
        .any(|c| c.is_control() || matches!(c, '\u{FEFF}' | '\u{2028}' | '\u{2029}' | '\u{85}'))
    {
        return true;
    }
    if s.contains(": ") || s.contains(" #") || s.ends_with(':') {
        return true;
    }
    if !matches!(Yaml::from_str(s), Yaml::String(_)) {
        return true;
    }
    let lower = s.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "y" | "n" | "yes" | "no" | "on" | "off" | "true" | "false" | "null" | "~" | "<<"
    ) {
        return true;
    }
    looks_numeric(s) || looks_like_date(s)
}

fn looks_numeric(s: &str) -> bool {
    if s.parse::<f64>().is_ok() {
        return true;
    }
    let body = s.trim_start_matches(['+', '-']);
    let has_digit = body.chars().any(|c| c.is_ascii_digit());
    // YAML 1.1 numbers: `1_000`, sexagesimal `1:20`, `0b101`, `.5`.
    has_digit
        && body
            .chars()
            .all(|c| c.is_ascii_hexdigit() || matches!(c, '_' | ':' | '.' | 'x' | 'o' | 'b'))
}

fn looks_like_date(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() >= 5 && bytes[..4].iter().all(u8::is_ascii_digit) && bytes[4] == b'-'
}

fn double_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 || c == '\u{7F}' => {
                out.push_str(&format!("\\x{:02X}", c as u32));
            }
            '\u{85}' | '\u{2028}' | '\u{2029}' | '\u{FEFF}' => {
                out.push_str(&format!("\\u{:04X}", c as u32));
            }
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use yaml_rust2::YamlLoader;

    fn reread(key: &str, value: &YamlValue) -> Yaml {
        let text = entry(key, value);
        let docs = YamlLoader::load_from_str(&text).expect("valid YAML");
        docs[0][key].clone()
    }

    #[test]
    fn plain_strings_stay_unquoted() {
        assert_eq!(scalar("tranquille"), "tranquille");
        assert_eq!(scalar("Iowan Old Style"), "Iowan Old Style");
        assert_eq!(scalar("📕"), "📕");
        assert_eq!(scalar("Lu le"), "Lu le");
        assert_eq!(scalar("sf:book.closed.fill"), "sf:book.closed.fill");
    }

    #[test]
    fn ambiguous_strings_are_double_quoted() {
        for s in [
            "",
            "yes",
            "No",
            "true",
            "null",
            "~",
            "1.0",
            "42",
            "0x1F",
            "2024-01-01",
            " lead",
            "trail ",
            "a: b",
            "a #b",
            "[[x]]",
            "#tag",
            "-x",
            "*x",
            "'x",
            "\"x",
            "1_000",
            "inf",
            "end:",
        ] {
            assert!(scalar(s).starts_with('"'), "{s:?} must be quoted");
        }
        assert_eq!(scalar("Titre : option C"), "\"Titre : option C\"");
    }

    #[test]
    fn every_string_reads_back_identically() {
        for s in [
            "plain",
            "with \"quotes\" and \\ backslash",
            "tab\there",
            "line\nbreak",
            "bell\u{7}",
            "nbsp\u{A0}",
            "ls\u{2028}",
            "bom\u{FEFF}",
            "€ and עברית",
            "{json}",
            "a,b",
            "yes",
            "12:30",
        ] {
            let value = reread("k", &YamlValue::Str(s.to_string()));
            assert_eq!(value.as_str(), Some(s), "{s:?}");
        }
    }

    #[test]
    fn numbers_take_their_shortest_form() {
        assert_eq!(float(1.0), "1");
        assert_eq!(float(1.4), "1.4");
        assert_eq!(float32(1.1), "1.1");
        assert_eq!(float32(1e20), "1e20");
        assert_eq!(float32(f32::NAN), ".nan");
        assert_eq!(float(0.0), "0");
        assert_eq!(float(-0.0), "0");
        assert_eq!(float32(-0.0), "0");
        assert_eq!(float(1e300), "1e300");
        assert_eq!(float(1.5e-7), "1.5e-7");
        assert_eq!(float(f64::NAN), ".nan");
        assert_eq!(float(f64::INFINITY), ".inf");
        assert_eq!(float(f64::NEG_INFINITY), "-.inf");
        for f in [1e300, 1.5e-7, -2.5, 123456.789] {
            let value = reread("n", &YamlValue::Float(f));
            assert_eq!(value.as_f64(), Some(f), "{f}");
        }
    }

    #[test]
    fn lists_and_maps_use_block_form() {
        let value = YamlValue::Seq(vec![
            YamlValue::Str("[[Frank Herbert]]".into()),
            YamlValue::Str("SF".into()),
        ]);
        assert_eq!(
            entry("Auteur", &value),
            "Auteur:\n  - \"[[Frank Herbert]]\"\n  - SF\n"
        );
        let views = YamlValue::Seq(vec![YamlValue::Map(vec![
            ("type".into(), YamlValue::Str("table".into())),
            ("name".into(), YamlValue::Str("Tous".into())),
            (
                "order".into(),
                YamlValue::Seq(vec![YamlValue::Str("file.name".into())]),
            ),
        ])]);
        assert_eq!(
            entry("views", &views),
            "views:\n  - type: table\n    name: Tous\n    order:\n      - file.name\n"
        );
        let nested = YamlValue::Map(vec![("a".into(), YamlValue::Int(1))]);
        assert_eq!(entry("m", &nested), "m:\n  a: 1\n");
        assert_eq!(entry("e", &YamlValue::Seq(vec![])), "e: []\n");
        assert_eq!(entry("e", &YamlValue::Map(vec![])), "e: {}\n");
        assert_eq!(entry("e", &YamlValue::Null), "e:\n");
        let deep = YamlValue::Seq(vec![
            YamlValue::Seq(vec![YamlValue::Bool(true)]),
            YamlValue::Null,
        ]);
        assert_eq!(entry("d", &deep), "d:\n  -\n    - true\n  -\n");
        let docs = YamlLoader::load_from_str(&entry("d", &deep)).expect("valid");
        assert_eq!(docs[0]["d"][0][0].as_bool(), Some(true));
    }

    #[test]
    fn mapping_keeps_the_given_order_and_bare_values() {
        let text = mapping(&[
            (
                "id".into(),
                YamlValue::Str("01859c1b-7f0f-4025-af35-b6ef2e213f06".into()),
            ),
            ("created".into(), YamlValue::Bare("2026-12-16T09:30".into())),
            ("pinkha_order".into(), YamlValue::Int(1)),
            ("pinkha_locked".into(), YamlValue::Bool(true)),
        ]);
        assert_eq!(
            text,
            "id: 01859c1b-7f0f-4025-af35-b6ef2e213f06\ncreated: 2026-12-16T09:30\npinkha_order: 1\npinkha_locked: true\n"
        );
    }
}
