//! A leaf's frontmatter (`VAULT-FORMAT.md` § 4, dates § 16).
//!
//! Read with `yaml-rust2`; written with [`yaml_emit`]. The source is kept
//! **per entry**: an unchanged property, a property Pinkha does not know
//! (`tags`, `aliases`, a book column), a comment — each is written back with
//! its exact text and in its place. Only a property whose value changed is
//! encoded again.

use std::collections::HashSet;

use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;
use yaml_rust2::{Yaml, YamlLoader};

use crate::domain::leaf::{InlineText, Leaf, ReaderSettings};

use super::inline_parse::parse_inline;
use super::inline_write::{Style, normalize, write_inline};
use super::{ASSETS_DIR, ParseContext, VaultFormatError, WriteContext, provisional_leaf_id};
use crate::infrastructure::vault::dates::{
    ZoneOffsets, parse_instant, parse_wall_clock, read_date_pair, same_instant, write_date_pair,
};
use crate::infrastructure::vault::file_name::{file_stem_for_title, without_duplicate_suffix};
use crate::infrastructure::vault::yaml_emit::{self, YamlValue};

/// The keys Pinkha owns, in the order it writes them (§ 4.1).
const KEYS: [&str; 28] = [
    "id",
    "title",
    "icon",
    "cover",
    "created",
    "pinkha_created",
    "published",
    "pinkha_published",
    "pinkha_pinned",
    "pinkha_order",
    "pinkha_locked",
    "pinkha_theme",
    "pinkha_accent",
    "pinkha_direction",
    "pinkha_notion_id",
    "pinkha_reader_font_scale",
    "pinkha_reader_font_family",
    "pinkha_reader_bold",
    "pinkha_reader_line_spacing",
    "pinkha_reader_paragraph_spacing",
    "pinkha_reader_letter_spacing",
    "pinkha_reader_word_spacing",
    "pinkha_reader_margin_scale",
    "pinkha_reader_justify",
    "pinkha_reader_dark_variant",
    "pinkha_reader_appearance",
    "pinkha_reader_custom_layout",
    "pinkha_deleted",
];

fn rank(key: &str) -> Option<usize> {
    KEYS.iter().position(|k| *k == key)
}

/// The frontmatter as read: its delimiters and its entries, each with its text.
#[derive(Debug, Clone)]
pub(crate) struct FrontmatterSource {
    open: String,
    close: String,
    entries: Vec<Entry>,
    /// True when the YAML could not be cut into one entry per key (a JSON
    /// frontmatter, a flow mapping): it is then rewritten whole when it changes.
    opaque: bool,
}

#[derive(Debug, Clone)]
struct Entry {
    key: Option<String>,
    source: String,
    value: Option<Yaml>,
}

pub(crate) struct ReadFrontmatter {
    pub leaf: Leaf,
    pub source: Option<FrontmatterSource>,
    pub body_start: usize,
    pub has_stored_id: bool,
    pub edited_outside: bool,
    pub deleted_at: Option<String>,
}

/// Splits `text` into lines that keep their line ending.
fn lines_with_endings(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

fn is_delimiter(line: &str, marks: &[&str]) -> bool {
    let line = line.trim_end_matches(['\n', '\r']);
    marks.contains(&line)
}

pub(crate) fn read(
    text: &str,
    ctx: &ParseContext<'_>,
) -> Result<ReadFrontmatter, VaultFormatError> {
    let lines = lines_with_endings(text);
    let opened = lines
        .first()
        .is_some_and(|l| is_delimiter(l, &["---"]) && l.ends_with('\n'));
    let close_index = if opened {
        lines
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, l)| is_delimiter(l, &["---", "..."]))
            .map(|(i, _)| i)
    } else {
        None
    };
    let Some(close_index) = close_index else {
        return Ok(build(None, Vec::new(), 0, ctx));
    };
    let yaml_lines = &lines[1..close_index];
    let yaml_text: String = yaml_lines.concat();
    let docs = YamlLoader::load_from_str(&yaml_text)
        .map_err(|e| VaultFormatError::InvalidFrontmatter(e.to_string()))?;
    let mapping = match docs.into_iter().next() {
        None | Some(Yaml::Null) => Vec::new(),
        Some(Yaml::Hash(hash)) => hash.into_iter().collect::<Vec<_>>(),
        Some(_) => return Err(VaultFormatError::FrontmatterNotAMapping),
    };
    let (entries, opaque) = split_entries(yaml_lines, &mapping);
    let body_start: usize = lines[..=close_index].iter().map(|l| l.len()).sum();
    let source = FrontmatterSource {
        open: lines[0].to_string(),
        close: lines[close_index].to_string(),
        entries,
        opaque,
    };
    Ok(build(Some(source), mapping, body_start, ctx))
}

/// One entry per top-level key, each with its exact lines; comments and
/// blank lines stay with the entry above them.
fn split_entries(lines: &[&str], mapping: &[(Yaml, Yaml)]) -> (Vec<Entry>, bool) {
    let mut entries: Vec<Entry> = Vec::new();
    for line in lines {
        let starts_entry = line
            .chars()
            .next()
            .is_some_and(|c| !matches!(c, ' ' | '\t' | '#' | '-' | '\n' | '\r'))
            && line.contains(':');
        if starts_entry || entries.is_empty() {
            entries.push(Entry {
                key: None,
                source: String::new(),
                value: None,
            });
        }
        if let Some(last) = entries.last_mut() {
            last.source.push_str(line);
        }
    }
    for entry in &mut entries {
        let Ok(docs) = YamlLoader::load_from_str(&entry.source) else {
            continue;
        };
        if let Some(Yaml::Hash(hash)) = docs.into_iter().next()
            && hash.len() == 1
            && let Some((key, value)) = hash.into_iter().next()
            && let Some(key) = yaml_text(&key)
        {
            entry.key = Some(key);
            entry.value = Some(value);
        }
    }
    let keys: Vec<String> = entries.iter().filter_map(|e| e.key.clone()).collect();
    let expected: Vec<String> = mapping.iter().filter_map(|(k, _)| yaml_text(k)).collect();
    let opaque = keys != expected || expected.len() != mapping.len();
    if opaque {
        let source = entries.iter().map(|e| e.source.as_str()).collect();
        return (
            vec![Entry {
                key: None,
                source,
                value: None,
            }],
            true,
        );
    }
    (entries, false)
}

/// A scalar as text (`1.0`, `true` and `42` included); `None` for lists,
/// mappings and null.
fn yaml_text(value: &Yaml) -> Option<String> {
    match value {
        Yaml::String(s) | Yaml::Real(s) => Some(s.clone()),
        Yaml::Integer(i) => Some(i.to_string()),
        Yaml::Boolean(b) => Some(b.to_string()),
        _ => None,
    }
}

fn yaml_number(value: &Yaml) -> Option<f64> {
    match value {
        Yaml::Integer(i) => Some(*i as f64),
        Yaml::Real(s) | Yaml::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

fn yaml_bool(value: &Yaml) -> Option<bool> {
    match value {
        Yaml::Boolean(b) => Some(*b),
        Yaml::String(s) => s.trim().parse::<bool>().ok(),
        _ => None,
    }
}

fn build(
    source: Option<FrontmatterSource>,
    mapping: Vec<(Yaml, Yaml)>,
    body_start: usize,
    ctx: &ParseContext<'_>,
) -> ReadFrontmatter {
    let get = |key: &str| {
        mapping
            .iter()
            .find(|(k, _)| yaml_text(k).as_deref() == Some(key))
            .map(|(_, v)| v)
    };
    let text = |key: &str| get(key).and_then(yaml_text);
    let stored_id = text("id").and_then(|s| Uuid::parse_str(s.trim()).ok());
    let has_stored_id = stored_id.is_some();
    let id = stored_id.unwrap_or_else(|| provisional_leaf_id(ctx.relative_path));
    let mut edited_outside = false;

    let stem: String = ctx.file_stem.nfc().collect();
    let title = match text("title") {
        Some(markdown) => {
            let runs = parse_inline(&markdown, ctx.links, &mut Vec::new());
            let derived = file_stem_for_title(&plain(&runs));
            let agrees =
                derived == stem || without_duplicate_suffix(&stem) == Some(derived.as_str());
            if agrees {
                runs
            } else {
                // Renamed in Obsidian: the file name wins (O7).
                edited_outside = true;
                plain_runs(ctx.file_stem)
            }
        }
        None => plain_runs(ctx.file_stem),
    };

    let created = read_date_pair(
        text("created").as_deref(),
        text("pinkha_created").as_deref(),
        ctx.zone,
    );
    let published = read_date_pair(
        text("published").as_deref(),
        text("pinkha_published").as_deref(),
        ctx.zone,
    );
    edited_outside |= created.as_ref().is_some_and(|d| d.edited_outside);
    edited_outside |= published.as_ref().is_some_and(|d| d.edited_outside);

    let reader_keys = &KEYS[15..27];
    let reader_settings = reader_keys
        .iter()
        .filter(|k| **k != "pinkha_reader_font_family")
        .any(|k| get(k).is_some())
        .then(|| read_reader_settings(&get));

    let leaf = Leaf {
        id,
        cover: text("cover").map(|v| decode_asset(&v)),
        icon: text("icon").map(|v| decode_asset(&v)),
        title,
        blocks: Vec::new(),
        shelf_id: ctx.shelf_id,
        parent_leaf_id: ctx.parent_leaf_id,
        locked: get("pinkha_locked").and_then(yaml_bool).unwrap_or(false),
        created_at: created.map(|d| d.value),
        accent_color: text("pinkha_accent"),
        text_direction: text("pinkha_direction"),
        theme: text("pinkha_theme"),
        published_at: published.map(|d| d.value).unwrap_or_default(),
        pinned_at: text("pinkha_pinned"),
        manual_order: get("pinkha_order")
            .and_then(yaml_number)
            .filter(|n| n.fract() == 0.0 && *n >= f64::from(i32::MIN) && *n <= f64::from(i32::MAX))
            .map(|n| n as i32),
        reader_settings,
        notion_id: text("pinkha_notion_id"),
    };
    ReadFrontmatter {
        leaf,
        source,
        body_start,
        has_stored_id,
        edited_outside,
        deleted_at: text("pinkha_deleted"),
    }
}

fn read_reader_settings<'a>(get: &dyn Fn(&str) -> Option<&'a Yaml>) -> ReaderSettings {
    let defaults = ReaderSettings {
        font_scale: 1.0,
        line_spacing: 1.4,
        paragraph_spacing: 0.6,
        theme_appearance: "settings".to_string(),
        ..ReaderSettings::default()
    };
    let number = |key: &str, fallback: f64| get(key).and_then(yaml_number).unwrap_or(fallback);
    let flag = |key: &str| get(key).and_then(yaml_bool).unwrap_or(false);
    ReaderSettings {
        // Parsed as an f32 directly: through an f64, a shortest f32 form could round twice.
        font_scale: get("pinkha_reader_font_scale")
            .and_then(|v| match v {
                Yaml::Integer(i) => Some(*i as f32),
                Yaml::Real(s) | Yaml::String(s) => s.trim().parse::<f32>().ok(),
                _ => None,
            })
            .unwrap_or(defaults.font_scale),
        font_family: get("pinkha_reader_font_family").and_then(yaml_text),
        bold: flag("pinkha_reader_bold"),
        line_spacing: number("pinkha_reader_line_spacing", defaults.line_spacing),
        paragraph_spacing: number(
            "pinkha_reader_paragraph_spacing",
            defaults.paragraph_spacing,
        ),
        letter_spacing: number("pinkha_reader_letter_spacing", 0.0),
        word_spacing: number("pinkha_reader_word_spacing", 0.0),
        margin_scale: number("pinkha_reader_margin_scale", 0.0),
        justify: flag("pinkha_reader_justify"),
        theme_dark_variant: flag("pinkha_reader_dark_variant"),
        theme_appearance: get("pinkha_reader_appearance")
            .and_then(yaml_text)
            .unwrap_or(defaults.theme_appearance),
        custom_layout_enabled: flag("pinkha_reader_custom_layout"),
    }
}

fn plain(runs: &[InlineText]) -> String {
    runs.iter().map(|r| r.content.as_str()).collect()
}

fn plain_runs(text: &str) -> Vec<InlineText> {
    if text.is_empty() {
        return Vec::new();
    }
    vec![InlineText {
        content: text.to_string(),
        styles: Vec::new(),
    }]
}

/// A file in the vault, by its name (`<uuid>.png`) or its path.
fn is_local_file(value: &str) -> bool {
    if value.contains("://") || value.starts_with("sf:") || value.starts_with("cover.") {
        return false;
    }
    let Some((stem, extension)) = value.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && (1..=5).contains(&extension.len())
        && extension.chars().all(|c| c.is_ascii_alphanumeric())
        && !value.chars().any(char::is_whitespace)
}

/// An icon or a cover as written: a file becomes a wikilink into `_assets/`
/// (`[[_assets/<uuid>.png]]`), anything else stays as it is.
fn encode_asset(value: &str) -> String {
    if is_local_file(value) && !value.contains('/') {
        format!("[[{ASSETS_DIR}/{value}]]")
    } else if value.contains('/') && !value.contains("://") {
        format!("[[{value}]]")
    } else {
        value.to_string()
    }
}

fn decode_asset(value: &str) -> String {
    let Some(inner) = value.strip_prefix("[[").and_then(|v| v.strip_suffix("]]")) else {
        return value.to_string();
    };
    match inner.strip_prefix(&format!("{ASSETS_DIR}/")) {
        Some(name) if !name.contains('/') && is_local_file(name) => name.to_string(),
        _ => inner.to_string(),
    }
}

/// The properties Pinkha writes for this leaf, in order.
fn desired(leaf: &Leaf, ctx: &WriteContext<'_>) -> Vec<(&'static str, YamlValue)> {
    let mut out: Vec<(&'static str, YamlValue)> = Vec::new();
    let snapshot = ctx.previous.map(|p| &p.snapshot);
    let some = |v: &Option<String>| v.clone().filter(|s| !s.is_empty());
    out.push(("id", YamlValue::Str(leaf.id.to_string())));
    let stem: String = ctx.file_stem.nfc().collect();
    let title_plain = plain(&leaf.title);
    let styled = normalize(&leaf.title)
        .iter()
        .any(|(_, style)| *style != Style::default());
    if styled || title_plain != stem {
        let markdown = write_inline(&leaf.title, ctx.links).replace('\n', "<br>");
        out.push(("title", YamlValue::Str(markdown)));
    }
    if let Some(icon) = some(&leaf.icon) {
        out.push(("icon", YamlValue::Str(encode_asset(&icon))));
    }
    if let Some(cover) = some(&leaf.cover) {
        out.push(("cover", YamlValue::Str(encode_asset(&cover))));
    }
    // An instant read from the file keeps its offset; a new one is written
    // in the zone of this write (§ 16).
    let zone_for = |now: Option<&str>, before: Option<&str>| -> Option<&dyn ZoneOffsets> {
        (now != before || snapshot.is_none()).then_some(ctx.zone)
    };
    if let Some(created) = leaf.created_at.as_deref() {
        let before = snapshot.and_then(|s| s.created_at.as_deref());
        push_date_pair(
            &mut out,
            ("created", "pinkha_created"),
            created,
            zone_for(Some(created), before),
        );
    }
    let published = leaf.published_at.as_str();
    let follows_created = leaf
        .created_at
        .as_deref()
        .is_some_and(|created| same_instant(created, published));
    if !published.is_empty() && !follows_created {
        let before = snapshot.map(|s| s.published_at.as_str());
        push_date_pair(
            &mut out,
            ("published", "pinkha_published"),
            published,
            zone_for(Some(published), before),
        );
    }
    if let Some(pinned) = some(&leaf.pinned_at) {
        out.push(("pinkha_pinned", date_scalar(&pinned)));
    }
    if let Some(order) = leaf.manual_order {
        out.push(("pinkha_order", YamlValue::Int(i64::from(order))));
    }
    if leaf.locked {
        out.push(("pinkha_locked", YamlValue::Bool(true)));
    }
    for (key, value) in [
        ("pinkha_theme", &leaf.theme),
        ("pinkha_accent", &leaf.accent_color),
        ("pinkha_direction", &leaf.text_direction),
        ("pinkha_notion_id", &leaf.notion_id),
    ] {
        if let Some(value) = some(value) {
            out.push((key, YamlValue::Str(value)));
        }
    }
    if let Some(r) = &leaf.reader_settings {
        out.push((
            "pinkha_reader_font_scale",
            YamlValue::Bare(yaml_emit::float32(r.font_scale)),
        ));
        if let Some(family) = &r.font_family {
            out.push(("pinkha_reader_font_family", YamlValue::Str(family.clone())));
        }
        out.push(("pinkha_reader_bold", YamlValue::Bool(r.bold)));
        out.push((
            "pinkha_reader_line_spacing",
            YamlValue::Float(r.line_spacing),
        ));
        out.push((
            "pinkha_reader_paragraph_spacing",
            YamlValue::Float(r.paragraph_spacing),
        ));
        out.push((
            "pinkha_reader_letter_spacing",
            YamlValue::Float(r.letter_spacing),
        ));
        out.push((
            "pinkha_reader_word_spacing",
            YamlValue::Float(r.word_spacing),
        ));
        out.push((
            "pinkha_reader_margin_scale",
            YamlValue::Float(r.margin_scale),
        ));
        out.push(("pinkha_reader_justify", YamlValue::Bool(r.justify)));
        out.push((
            "pinkha_reader_dark_variant",
            YamlValue::Bool(r.theme_dark_variant),
        ));
        out.push((
            "pinkha_reader_appearance",
            YamlValue::Str(r.theme_appearance.clone()),
        ));
        out.push((
            "pinkha_reader_custom_layout",
            YamlValue::Bool(r.custom_layout_enabled),
        ));
    }
    if let Some(deleted) = ctx.deleted_at.filter(|d| !d.is_empty()) {
        out.push(("pinkha_deleted", date_scalar(deleted)));
    }
    out
}

fn push_date_pair(
    out: &mut Vec<(&'static str, YamlValue)>,
    (wall_key, exact_key): (&'static str, &'static str),
    value: &str,
    localize_in: Option<&dyn ZoneOffsets>,
) {
    match write_date_pair(value, localize_in) {
        Some((wall, exact)) => {
            out.push((wall_key, YamlValue::Bare(wall)));
            out.push((exact_key, YamlValue::Bare(exact)));
        }
        None => out.push((wall_key, YamlValue::Str(value.to_string()))),
    }
}

/// A date-time written bare, as Obsidian writes them; anything else quoted.
fn date_scalar(value: &str) -> YamlValue {
    if parse_instant(value).is_some() && !yaml_emit::needs_quotes(&format!("x{value}")) {
        YamlValue::Bare(value.trim().to_string())
    } else {
        YamlValue::Str(value.to_string())
    }
}

/// Whether a property as read already says what Pinkha would write.
fn same_value(read: &Yaml, wanted: &YamlValue) -> bool {
    match wanted {
        YamlValue::Str(s) => yaml_text(read).as_deref() == Some(s.as_str()),
        YamlValue::Int(i) => yaml_number(read) == Some(*i as f64),
        YamlValue::Bool(b) => yaml_bool(read) == Some(*b),
        YamlValue::Float(f) => yaml_number(read) == Some(*f),
        YamlValue::Bare(s) => {
            let Some(text) = yaml_text(read) else {
                return false;
            };
            if let (Some(a), Some(b)) = (parse_instant(&text), parse_instant(s)) {
                return a == b && a.offset() == b.offset();
            }
            if let (Some(a), Some(b)) = (parse_wall_clock(&text), parse_wall_clock(s)) {
                return a == b;
            }
            if let (Ok(a), Ok(b)) = (text.trim().parse::<f32>(), s.parse::<f32>()) {
                return a == b;
            }
            text == *s
        }
        YamlValue::Null | YamlValue::Seq(_) | YamlValue::Map(_) => false,
    }
}

pub(crate) fn write(leaf: &Leaf, ctx: &WriteContext<'_>) -> String {
    let desired = desired(leaf, ctx);
    let Some(previous) = ctx.previous.and_then(|p| p.frontmatter.as_ref()) else {
        let pairs: Vec<(String, YamlValue)> = desired
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        return format!("---\n{}---\n", yaml_emit::mapping(&pairs));
    };
    if previous.opaque {
        return rewrite_opaque(previous, desired);
    }
    let mut out: Vec<(Option<String>, String)> = Vec::new();
    let mut written: HashSet<&str> = HashSet::new();
    for entry in &previous.entries {
        let known = entry.key.as_deref().filter(|k| rank(k).is_some());
        match known {
            Some(key) => {
                let Some((name, wanted)) = desired.iter().find(|(k, _)| *k == key) else {
                    continue;
                };
                written.insert(name);
                let unchanged = entry.value.as_ref().is_some_and(|v| same_value(v, wanted));
                let text = if unchanged {
                    entry.source.clone()
                } else {
                    // Comments and blank lines that followed the old value stay.
                    let trailing = trailing_comments(&entry.source);
                    format!("{}{trailing}", yaml_emit::entry(key, wanted))
                };
                out.push((Some(key.to_string()), text));
            }
            None => out.push((entry.key.clone(), entry.source.clone())),
        }
    }
    for (key, wanted) in &desired {
        if written.contains(key) {
            continue;
        }
        let Some(my_rank) = rank(key) else {
            continue;
        };
        let ranks: Vec<Option<usize>> = out
            .iter()
            .map(|(k, _)| k.as_deref().and_then(rank))
            .collect();
        let position = ranks
            .iter()
            .rposition(|r| r.is_some_and(|r| r < my_rank))
            .map(|p| p + 1)
            .or_else(|| ranks.iter().position(|r| r.is_some_and(|r| r > my_rank)))
            .unwrap_or(0);
        out.insert(
            position,
            (Some(key.to_string()), yaml_emit::entry(key, wanted)),
        );
    }
    let body: String = out.into_iter().map(|(_, text)| text).collect();
    format!("{}{body}{}", previous.open, previous.close)
}

/// The comment and blank lines at the end of an entry's text.
fn trailing_comments(source: &str) -> String {
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
    let keep = lines
        .iter()
        .rev()
        .take_while(|l| {
            let t = l.trim();
            t.is_empty() || t.starts_with('#')
        })
        .count();
    lines[lines.len() - keep..].concat()
}

fn rewrite_opaque(previous: &FrontmatterSource, desired: Vec<(&'static str, YamlValue)>) -> String {
    let yaml: String = previous.entries.iter().map(|e| e.source.as_str()).collect();
    let mut pairs: Vec<(String, YamlValue)> = desired
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    if let Ok(docs) = YamlLoader::load_from_str(&yaml)
        && let Some(Yaml::Hash(hash)) = docs.into_iter().next()
    {
        for (key, value) in hash {
            if let Some(key) = yaml_text(&key).filter(|k| rank(k).is_none()) {
                pairs.push((key, yaml_value(value)));
            }
        }
    }
    format!(
        "{}{}{}",
        previous.open,
        yaml_emit::mapping(&pairs),
        previous.close
    )
}

fn yaml_value(value: Yaml) -> YamlValue {
    match value {
        Yaml::String(s) => YamlValue::Str(s),
        Yaml::Integer(i) => YamlValue::Int(i),
        Yaml::Real(s) => YamlValue::Bare(s),
        Yaml::Boolean(b) => YamlValue::Bool(b),
        Yaml::Array(items) => YamlValue::Seq(items.into_iter().map(yaml_value).collect()),
        Yaml::Hash(hash) => YamlValue::Map(
            hash.into_iter()
                .filter_map(|(k, v)| yaml_text(&k).map(|k| (k, yaml_value(v))))
                .collect(),
        ),
        Yaml::Null | Yaml::Alias(_) | Yaml::BadValue => YamlValue::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assets_are_wikilinks_into_the_assets_folder() {
        let png = "3202ea4c-9e30-4214-853c-7f78d363559a.png";
        assert_eq!(encode_asset(png), format!("[[_assets/{png}]]"));
        assert_eq!(decode_asset(&encode_asset(png)), png);
        assert_eq!(encode_asset("Images/x.jpg"), "[[Images/x.jpg]]");
        assert_eq!(decode_asset("[[Images/x.jpg]]"), "Images/x.jpg");
        for kept in [
            "📕",
            "sf:book.closed.fill",
            "cover.aurora",
            "https://a.org/x.png",
        ] {
            assert_eq!(encode_asset(kept), kept);
            assert_eq!(decode_asset(kept), kept);
        }
        assert_eq!(decode_asset("[[_assets/noext]]"), "_assets/noext");
    }

    #[test]
    fn trailing_comments_survive_a_rewrite() {
        assert_eq!(trailing_comments("a: 1\n# note\n\n"), "# note\n\n");
        assert_eq!(trailing_comments("a: 1\n"), "");
    }

    #[test]
    fn values_compare_by_meaning() {
        assert!(same_value(
            &Yaml::Real("1.0".into()),
            &YamlValue::Str("1.0".into())
        ));
        assert!(same_value(&Yaml::Integer(3), &YamlValue::Int(3)));
        assert!(same_value(
            &Yaml::String("true".into()),
            &YamlValue::Bool(true)
        ));
        assert!(same_value(&Yaml::Integer(1), &YamlValue::Float(1.0)));
        assert!(same_value(
            &Yaml::String("2026-12-16T09:30:00.000+01:00".into()),
            &YamlValue::Bare("2026-12-16T09:30:00+01:00".into())
        ));
        assert!(!same_value(
            &Yaml::String("2026-12-16T08:30:00Z".into()),
            &YamlValue::Bare("2026-12-16T09:30:00+01:00".into())
        ));
        assert!(same_value(
            &Yaml::String("2026-12-16 09:30".into()),
            &YamlValue::Bare("2026-12-16T09:30".into())
        ));
        assert!(same_value(
            &Yaml::Real("1.1".into()),
            &YamlValue::Bare("1.1".into())
        ));
        assert!(same_value(
            &Yaml::String("x".into()),
            &YamlValue::Bare("x".into())
        ));
        assert!(!same_value(&Yaml::Null, &YamlValue::Bare("x".into())));
        assert!(!same_value(&Yaml::Null, &YamlValue::Null));
    }

    #[test]
    fn yaml_values_convert_for_an_opaque_rewrite() {
        let docs = YamlLoader::load_from_str("{a: [1, 2.5, true, ~], b: {c: d}}").expect("yaml");
        let Some(Yaml::Hash(hash)) = docs.into_iter().next() else {
            panic!("mapping");
        };
        let values: Vec<YamlValue> = hash.into_iter().map(|(_, v)| yaml_value(v)).collect();
        assert_eq!(
            values,
            vec![
                YamlValue::Seq(vec![
                    YamlValue::Int(1),
                    YamlValue::Bare("2.5".into()),
                    YamlValue::Bool(true),
                    YamlValue::Null,
                ]),
                YamlValue::Map(vec![("c".into(), YamlValue::Str("d".into()))]),
            ]
        );
    }
}
