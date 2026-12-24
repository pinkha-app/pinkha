//! A leaf's frontmatter (`VAULT-FORMAT.md` § 4, dates § 16).
//!
//! Read with `yaml-rust2`; written with the vault's [`yaml`] emitter, in
//! Obsidian's form. The source is kept
//! **per entry**: an unchanged property, a property Pinkha does not know
//! (`tags`, `aliases`, a book column), a comment — each is written back with
//! its exact text and in its place. Only a property whose value changed is
//! encoded again.

use std::collections::HashSet;

use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;
use yaml_rust2::yaml::Hash;
use yaml_rust2::{Yaml, YamlLoader};

use crate::domain::leaf::{InlineText, Leaf, ReaderSettings};

use super::inline_parse::parse_inline;
use super::inline_write::{Style, in_a_title, normalize_styles, write_inline};
use super::{
    ASSETS_DIR, LeafSource, ParseContext, RowFrontmatter, VaultFormatError, WriteContext,
    provisional_leaf_id,
};
use crate::infrastructure::vault::book_format::row::{FrontmatterValue, frontmatter_entry};
use crate::infrastructure::vault::dates::{
    InstantRead, WallClockZone, is_date_only, parse_instant, parse_wall_clock, read_instant_pair,
    same_date, write_instant_pair,
};
use crate::infrastructure::vault::file_name::{file_stem_for_title, without_duplicate_suffix};
use crate::infrastructure::vault::yaml::{self, Node};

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
    pub mapping: Hash,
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
        return Ok(build(None, Hash::new(), 0, ctx));
    };
    let yaml_lines = &lines[1..close_index];
    let yaml_text: String = yaml_lines.concat();
    let docs = YamlLoader::load_from_str(&yaml_text)
        .map_err(|e| VaultFormatError::InvalidYaml(e.to_string()))?;
    let mapping = match docs.into_iter().next() {
        None | Some(Yaml::Null) => Hash::new(),
        Some(Yaml::Hash(hash)) => hash,
        Some(_) => {
            return Err(VaultFormatError::invalid(
                "frontmatter",
                "not a mapping of properties",
            ));
        }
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
fn split_entries(lines: &[&str], mapping: &Hash) -> (Vec<Entry>, bool) {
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
    mapping: Hash,
    body_start: usize,
    ctx: &ParseContext<'_>,
) -> ReadFrontmatter {
    let get = |key: &str| mapping.get(&Yaml::String(key.to_string()));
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

    let created = read_instant_pair(
        text("created").as_deref(),
        text("pinkha_created").as_deref(),
        ctx.zone,
    );
    let published = match (text("published"), text("pinkha_published")) {
        // A publication date without a time stays a date (§ 21): a book
        // whose publish date follows a Date column gives its rows that
        // date as it is, and the app shows a day, not a midnight.
        (Some(wall), None) if is_date_only(wall.trim()) => Some(InstantRead {
            value: wall.trim().to_string(),
            edited_outside: false,
        }),
        (wall, exact) => read_instant_pair(wall.as_deref(), exact.as_deref(), ctx.zone),
    };
    edited_outside |= created.as_ref().is_some_and(|d| d.edited_outside);
    edited_outside |= published.as_ref().is_some_and(|d| d.edited_outside);

    let reader_keys = &KEYS[15..27];
    let reader_settings = reader_keys
        .iter()
        .filter(|k| **k != "pinkha_reader_font_family")
        .any(|k| get(k).is_some())
        .then(|| read_reader_settings(&get));

    let deleted_at = text("pinkha_deleted");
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
        deleted_at,
        mapping,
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

/// True for an icon or a cover that names a file of `_assets/`
/// (`<uuid>.png`): what the migration copies there.
pub fn is_asset_name(value: &str) -> bool {
    is_local_file(value) && !value.contains('/')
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

/// What Pinkha wants a key to say: a value of its own, or a book column's
/// value written the book codec's way.
enum Wanted {
    Value(Node),
    Row(FrontmatterValue),
}

impl Wanted {
    /// The entry's lines, ending with a newline.
    fn text(&self, key: &str) -> String {
        match self {
            Self::Value(node) => yaml::emit(&Node::Map(vec![(key.to_string(), node.clone())])),
            Self::Row(value) => format!("{}\n", frontmatter_entry(key, value)),
        }
    }

    /// Whether a property as read already says this.
    fn matches(&self, read: &Yaml, source: &str, key: &str) -> bool {
        match self {
            Self::Value(node) => same_value(read, node),
            Self::Row(value) => value.to_yaml() == *read || self.text(key) == source,
        }
    }
}

/// The properties Pinkha writes for this leaf, in order: its own keys
/// (§ 4.1), then the row's column values.
fn desired(leaf: &Leaf, ctx: &WriteContext<'_>) -> Vec<(String, Wanted)> {
    let mut out: Vec<(String, Wanted)> = Vec::new();
    let mut put = |key: &str, node: Node| out.push((key.to_string(), Wanted::Value(node)));
    let snapshot = ctx.previous.map(|p| &p.snapshot);
    let some = |v: &Option<String>| v.clone().filter(|s| !s.is_empty());
    put("id", Node::str(leaf.id.to_string()));
    let stem: String = ctx.file_stem.nfc().collect();
    let title = in_a_title(&leaf.title);
    let styled = normalize_styles(&title)
        .iter()
        .any(|(_, style)| *style != Style::default());
    if styled || plain(&title) != stem {
        put(
            "title",
            Node::str(write_inline(&title, ctx.links).replace('\n', "<br>")),
        );
    }
    if let Some(icon) = some(&leaf.icon) {
        put("icon", Node::str(encode_asset(&icon)));
    }
    if let Some(cover) = some(&leaf.cover) {
        put("cover", Node::str(encode_asset(&cover)));
    }
    // An instant read from the file keeps its offset; a new one is written
    // in the zone of this write (§ 16).
    let zone_for = |now: &str, before: Option<&str>| -> Option<&dyn WallClockZone> {
        (snapshot.is_none() || before != Some(now)).then_some(ctx.zone)
    };
    if let Some(created) = leaf.created_at.as_deref() {
        let before = snapshot.and_then(|s| s.created_at.as_deref());
        for (key, node) in date_pair(
            ("created", "pinkha_created"),
            created,
            zone_for(created, before),
        ) {
            put(key, node);
        }
    }
    let published = leaf.published_at.as_str();
    let follows_created = leaf
        .created_at
        .as_deref()
        .is_some_and(|created| same_date(created, published));
    if !published.is_empty() && !follows_created {
        let before = snapshot.map(|s| s.published_at.as_str());
        for (key, node) in date_pair(
            ("published", "pinkha_published"),
            published,
            zone_for(published, before),
        ) {
            put(key, node);
        }
    }
    if let Some(pinned) = some(&leaf.pinned_at) {
        put("pinkha_pinned", Node::Str(pinned));
    }
    if let Some(order) = leaf.manual_order {
        put("pinkha_order", Node::Int(i64::from(order)));
    }
    if leaf.locked {
        put("pinkha_locked", Node::Bool(true));
    }
    for (key, value) in [
        ("pinkha_theme", &leaf.theme),
        ("pinkha_accent", &leaf.accent_color),
        ("pinkha_direction", &leaf.text_direction),
        ("pinkha_notion_id", &leaf.notion_id),
    ] {
        if let Some(value) = some(value) {
            put(key, Node::Str(value));
        }
    }
    if let Some(r) = &leaf.reader_settings {
        put(
            "pinkha_reader_font_scale",
            Node::Float(f32_as_shortest_f64(r.font_scale)),
        );
        if let Some(family) = &r.font_family {
            put("pinkha_reader_font_family", Node::str(family.clone()));
        }
        put("pinkha_reader_bold", Node::Bool(r.bold));
        put("pinkha_reader_line_spacing", Node::Float(r.line_spacing));
        put(
            "pinkha_reader_paragraph_spacing",
            Node::Float(r.paragraph_spacing),
        );
        put(
            "pinkha_reader_letter_spacing",
            Node::Float(r.letter_spacing),
        );
        put("pinkha_reader_word_spacing", Node::Float(r.word_spacing));
        put("pinkha_reader_margin_scale", Node::Float(r.margin_scale));
        put("pinkha_reader_justify", Node::Bool(r.justify));
        put(
            "pinkha_reader_dark_variant",
            Node::Bool(r.theme_dark_variant),
        );
        put(
            "pinkha_reader_appearance",
            Node::str(r.theme_appearance.clone()),
        );
        put(
            "pinkha_reader_custom_layout",
            Node::Bool(r.custom_layout_enabled),
        );
    }
    if let Some(deleted) = ctx.deleted_at.filter(|d| !d.is_empty()) {
        put("pinkha_deleted", Node::str(deleted));
    }
    if let Some(row) = ctx.row {
        for (key, value) in row.entries {
            out.push((key.clone(), Wanted::Row(value.clone())));
        }
    }
    out
}

/// The decimal that names an `f32` (`1.1`), as an `f64`: written through an
/// `f64`, `1.1_f32` would read `1.100000023841858`.
fn f32_as_shortest_f64(value: f32) -> f64 {
    format!("{value}")
        .parse::<f64>()
        .unwrap_or(f64::from(value))
}

fn date_pair(
    (wall_key, exact_key): (&'static str, &'static str),
    value: &str,
    localize_in: Option<&dyn WallClockZone>,
) -> Vec<(&'static str, Node)> {
    match write_instant_pair(value, localize_in) {
        Some((wall, exact)) => vec![(wall_key, Node::Str(wall)), (exact_key, Node::Str(exact))],
        None => vec![(wall_key, Node::str(value))],
    }
}

/// Whether a property as read already says what Pinkha would write.
fn same_value(read: &Yaml, wanted: &Node) -> bool {
    match wanted {
        Node::Str(s) => {
            let Some(text) = yaml_text(read) else {
                return false;
            };
            if let (Some(a), Some(b)) = (parse_instant(&text), parse_instant(s)) {
                return a == b && a.offset() == b.offset();
            }
            if let (Some(a), Some(b)) = (parse_wall_clock(&text), parse_wall_clock(s)) {
                return a == b;
            }
            text == *s
        }
        Node::Int(i) => yaml_number(read) == Some(*i as f64),
        Node::Float(f) => yaml_number(read) == Some(*f),
        Node::Bool(b) => yaml_bool(read) == Some(*b),
        Node::Null | Node::Seq(_) | Node::Map(_) => false,
    }
}

/// The keys this write owns: Pinkha's, and the book's for a row.
fn owned(key: &str, ctx: &WriteContext<'_>) -> bool {
    rank(key).is_some() || ctx.row.is_some_and(|row| row.keys.iter().any(|k| k == key))
}

/// The order a new key is placed by: Pinkha's keys, then the row's.
fn order_of(key: &str, ctx: &WriteContext<'_>) -> Option<usize> {
    rank(key).or_else(|| {
        ctx.row
            .and_then(|row| row.entries.iter().position(|(k, _)| k == key))
            .map(|i| KEYS.len() + i)
    })
}

/// True when the row's values are already in the frontmatter as read.
pub(crate) fn row_unchanged(row: RowFrontmatter<'_>, previous: &LeafSource) -> bool {
    let Some(source) = &previous.frontmatter else {
        return row.entries.is_empty();
    };
    let present: Vec<&Entry> = source
        .entries
        .iter()
        .filter(|e| e.key.as_ref().is_some_and(|k| row.keys.contains(k)))
        .collect();
    present.len() == row.entries.len()
        && row.entries.iter().all(|(key, value)| {
            present.iter().any(|e| {
                e.key.as_deref() == Some(key.as_str())
                    && e.value
                        .as_ref()
                        .is_some_and(|v| Wanted::Row(value.clone()).matches(v, &e.source, key))
            })
        })
}

pub(crate) fn write(leaf: &Leaf, ctx: &WriteContext<'_>) -> String {
    let desired = desired(leaf, ctx);
    let Some(previous) = ctx.previous.and_then(|p| p.frontmatter.as_ref()) else {
        let body: String = desired.iter().map(|(k, w)| w.text(k)).collect();
        return format!("---\n{body}---\n");
    };
    if previous.opaque {
        return rewrite_opaque(previous, &desired, ctx);
    }
    let mut out: Vec<(Option<String>, String)> = Vec::new();
    let mut written: HashSet<&str> = HashSet::new();
    for entry in &previous.entries {
        match entry.key.as_deref().filter(|k| owned(k, ctx)) {
            Some(key) => {
                let Some((name, wanted)) = desired.iter().find(|(k, _)| k == key) else {
                    continue;
                };
                written.insert(name);
                let unchanged = entry
                    .value
                    .as_ref()
                    .is_some_and(|v| wanted.matches(v, &entry.source, key));
                let text = if unchanged {
                    entry.source.clone()
                } else {
                    // Comments and blank lines that followed the old value stay.
                    format!("{}{}", wanted.text(key), trailing_comments(&entry.source))
                };
                out.push((Some(key.to_string()), text));
            }
            None => out.push((entry.key.clone(), entry.source.clone())),
        }
    }
    for (key, wanted) in &desired {
        if written.contains(key.as_str()) {
            continue;
        }
        let Some(mine) = order_of(key, ctx) else {
            continue;
        };
        let orders: Vec<Option<usize>> = out
            .iter()
            .map(|(k, _)| k.as_deref().and_then(|k| order_of(k, ctx)))
            .collect();
        let position = orders
            .iter()
            .rposition(|o| o.is_some_and(|o| o < mine))
            .map(|p| p + 1)
            .or_else(|| orders.iter().position(|o| o.is_some_and(|o| o > mine)))
            .unwrap_or(0);
        out.insert(position, (Some(key.clone()), wanted.text(key)));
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

/// A frontmatter that could not be cut per key is written whole: Pinkha's
/// keys, then every other key as read.
fn rewrite_opaque(
    previous: &FrontmatterSource,
    desired: &[(String, Wanted)],
    ctx: &WriteContext<'_>,
) -> String {
    let yaml_text: String = previous.entries.iter().map(|e| e.source.as_str()).collect();
    let mut body: String = desired.iter().map(|(k, w)| w.text(k)).collect();
    if let Ok(Node::Map(entries)) = yaml::load(&yaml_text) {
        let others: Vec<(String, Node)> = entries
            .into_iter()
            .filter(|(k, _)| !owned(k, ctx))
            .collect();
        body.push_str(&yaml::emit(&Node::Map(others)));
    }
    format!("{}{body}{}", previous.open, previous.close)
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
            &Node::Str("1.0".into())
        ));
        assert!(same_value(&Yaml::Integer(3), &Node::Int(3)));
        assert!(same_value(&Yaml::String("true".into()), &Node::Bool(true)));
        assert!(same_value(&Yaml::Integer(1), &Node::Float(1.0)));
        assert!(same_value(
            &Yaml::String("2026-12-16T09:30:00.000+01:00".into()),
            &Node::Str("2026-12-16T09:30:00+01:00".into())
        ));
        assert!(!same_value(
            &Yaml::String("2026-12-16T08:30:00Z".into()),
            &Node::Str("2026-12-16T09:30:00+01:00".into())
        ));
        assert!(same_value(
            &Yaml::String("2026-12-16 09:30".into()),
            &Node::Str("2026-12-16T09:30".into())
        ));
        assert!(same_value(
            &Yaml::Real("1.1".into()),
            &Node::Str("1.1".into())
        ));
        assert!(same_value(
            &Yaml::String("x".into()),
            &Node::Str("x".into())
        ));
        assert!(!same_value(&Yaml::Null, &Node::Str("x".into())));
        assert!(!same_value(&Yaml::Null, &Node::Null));
        assert_eq!(f32_as_shortest_f64(1.1), 1.1);
    }
}
