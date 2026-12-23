//! What Obsidian does to a `.base` when it opens it.
//!
//! Obsidian 1.15.1 parses the file, keeps what it does not know, and saves
//! it back right away (VAULT-FORMAT § 15). This module reproduces that
//! transformation on the YAML tree, from Obsidian's own code (`QueryConfig`
//! `parse` / `getSerializable` and the view config `serialize`, read in its
//! bundle on 2026-12-16):
//!
//! - top level: unknown keys first, in their order (so `pinkha:` comes
//!   first), then `filters`, `formulas`, `properties`, `views`,
//!   `newItemFolder`, `newItemTemplate`; `display` is folded into
//!   `properties.<id>.displayName` and dropped;
//! - each view: `type`, `name`, `filters`, `groupBy`, `groupOrder`, `order`,
//!   `sort`, `limit`, `summaries`, then its unknown keys in their order;
//! - property ids in `order`, `sort`, `groupBy` and `summaries` lose a
//!   redundant `note.` prefix (`note.Statut` → `Statut`); an expression such
//!   as `note["Lu le"]` is not a prefix, and stays;
//! - invalid `sort` entries, a non-positive `limit`, empty `properties`
//!   entries and an empty `formulas` are dropped.
//!
//! Pinkha writes the result of this transformation, so that Obsidian's
//! rewrite on open finds nothing to change (§ 17).

use super::yaml::Node;

const TOP_LEVEL_KNOWN: [&str; 7] = [
    "views",
    "filters",
    "display",
    "properties",
    "formulas",
    "newItemFolder",
    "newItemTemplate",
];

const VIEW_KNOWN: [&str; 9] = [
    "type",
    "name",
    "filters",
    "groupBy",
    "groupOrder",
    "summaries",
    "order",
    "sort",
    "limit",
];

/// Obsidian's rewrite of a whole `.base` tree.
pub fn normalise(root: &Node) -> Node {
    let Some(entries) = root.as_map() else {
        return root.clone();
    };
    let mut out: Vec<(String, Node)> = entries
        .iter()
        .filter(|(k, _)| !TOP_LEVEL_KNOWN.contains(&k.as_str()))
        .cloned()
        .collect();

    if let Some(filters) = root.get("filters").filter(|f| is_truthy(f)) {
        out.push(("filters".into(), filters.clone()));
    }
    if let Some(formulas @ Node::Map(entries)) = root.get("formulas")
        && !entries.is_empty()
    {
        out.push(("formulas".into(), formulas.clone()));
    }
    let properties = normalise_properties(root.get("properties"), root.get("display"));
    if !properties.is_empty() {
        out.push(("properties".into(), Node::Map(properties)));
    }
    if let Some(Node::Seq(views)) = root.get("views") {
        out.push((
            "views".into(),
            Node::Seq(views.iter().map(normalise_view).collect()),
        ));
    }
    for key in ["newItemFolder", "newItemTemplate"] {
        if let Some(value) = root.get(key).filter(|v| is_truthy(v)) {
            out.push((key.into(), value.clone()));
        }
    }
    Node::Map(out)
}

fn normalise_properties(properties: Option<&Node>, display: Option<&Node>) -> Vec<(String, Node)> {
    let mut out: Vec<(String, Node)> = Vec::new();
    if let Some(Node::Map(entries)) = properties {
        for (key, value) in entries {
            let Node::Map(fields) = value else {
                continue;
            };
            let mut entry: Vec<(String, Node)> = fields
                .iter()
                .filter(|(k, _)| k != "displayName")
                .cloned()
                .collect();
            if let Some(name) = value.get_str("displayName").filter(|n| !n.is_empty()) {
                entry.push(("displayName".into(), Node::str(name)));
            }
            out.push((key.clone(), Node::Map(entry)));
        }
    }
    // The legacy `display` section only fills a display name not set yet.
    if let Some(Node::Map(display)) = display {
        for (key, value) in display {
            let Some(name) = value.as_str().filter(|n| !n.is_empty()) else {
                continue;
            };
            let id = to_full_property_id(key);
            match out.iter_mut().find(|(k, _)| *k == id) {
                Some((_, Node::Map(fields))) => {
                    if !fields.iter().any(|(k, _)| k == "displayName") {
                        fields.push(("displayName".into(), Node::str(name)));
                    }
                }
                _ => out.push((id, Node::Map(vec![("displayName".into(), Node::str(name))]))),
            }
        }
    }
    out.retain(|(_, v)| v.as_map().is_some_and(|m| !m.is_empty()));
    out
}

fn normalise_view(view: &Node) -> Node {
    let Some(fields) = view.as_map() else {
        return view.clone();
    };
    let mut out: Vec<(String, Node)> = Vec::new();
    for key in ["type", "name"] {
        if let Some(value) = view.get(key) {
            out.push((key.into(), value.clone()));
        }
    }
    if let Some(filters) = view.get("filters").filter(|f| is_truthy(f)) {
        out.push(("filters".into(), filters.clone()));
    }
    let group_by = view.get("groupBy").and_then(|g| {
        let property = g.get_str("property").filter(|p| !p.is_empty())?;
        let direction = g
            .get_str("direction")
            .filter(|d| *d == "ASC" || *d == "DESC")?;
        Some(Node::Map(vec![
            ("property".into(), Node::str(short_property_id(property))),
            ("direction".into(), Node::str(direction)),
        ]))
    });
    if let Some(group_by) = group_by {
        out.push(("groupBy".into(), group_by));
        if let Some(order @ Node::Seq(_)) = view.get("groupOrder") {
            out.push(("groupOrder".into(), order.clone()));
        }
    }
    if let Some(Node::Seq(order)) = view.get("order") {
        let order = order
            .iter()
            .map(|item| match item.scalar_text() {
                Some(text) => Node::str(short_property_id(&text)),
                None => item.clone(),
            })
            .collect();
        out.push(("order".into(), Node::Seq(order)));
    }
    if let Some(Node::Seq(sort)) = view.get("sort") {
        let sort = sort.iter().filter_map(normalise_sort_entry).collect();
        out.push(("sort".into(), Node::Seq(sort)));
    }
    if let Some(limit) = view.get("limit") {
        let positive = match limit {
            Node::Int(i) => *i > 0,
            Node::Float(f) => *f > 0.0,
            _ => false,
        };
        if positive {
            out.push(("limit".into(), limit.clone()));
        }
    }
    if let Some(Node::Map(summaries)) = view.get("summaries") {
        let summaries = summaries
            .iter()
            .map(|(k, v)| (short_property_id(k), v.clone()))
            .collect();
        out.push(("summaries".into(), Node::Map(summaries)));
    }
    // A view's own fields shadow same-named unknown keys when Obsidian
    // serialises it (`Object.hasOwn(this, key)`).
    for (key, value) in fields {
        if !VIEW_KNOWN.contains(&key.as_str()) && key != "query" && key != "data" {
            out.push((key.clone(), value.clone()));
        }
    }
    Node::Map(out)
}

fn normalise_sort_entry(entry: &Node) -> Option<Node> {
    let property = entry
        .get_str("column")
        .filter(|c| !c.is_empty())
        .or_else(|| entry.get_str("property"))
        .filter(|p| !p.is_empty())?;
    let direction = entry
        .get_str("direction")
        .filter(|d| *d == "ASC" || *d == "DESC")?;
    Some(Node::Map(vec![
        ("property".into(), Node::str(short_property_id(property))),
        ("direction".into(), Node::str(direction)),
    ]))
}

fn is_truthy(node: &Node) -> bool {
    match node {
        Node::Null => false,
        Node::Bool(b) => *b,
        Node::Int(i) => *i != 0,
        Node::Float(f) => *f != 0.0 && !f.is_nan(),
        Node::Str(s) => !s.is_empty(),
        Node::Seq(_) | Node::Map(_) => true,
    }
}

/// Obsidian's `nl`: a bare name is a note property.
pub fn to_full_property_id(id: &str) -> String {
    if id.starts_with("note.") || id.starts_with("formula.") || id.starts_with("file.") {
        id.to_string()
    } else if id == "file" {
        "file.file".to_string()
    } else {
        format!("note.{id}")
    }
}

/// Obsidian's `u3` after `nl`: the shortest form that reads back the same.
pub fn short_property_id(id: &str) -> String {
    let full = to_full_property_id(id);
    if let Some(name) = full.strip_prefix("note.").filter(|n| !n.is_empty()) {
        let first = name.split('.').next().unwrap_or(name);
        return if ["file", "formula", "note"].contains(&first) {
            full
        } else {
            name.to_string()
        };
    }
    if full == "file.file" {
        return "file".to_string();
    }
    full
}

/// What a property id designates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropertyId {
    /// A frontmatter property of the note.
    Note(String),
    /// An implicit file property: `file.name`, `file.ctime`…
    File(String),
    /// A formula of the base.
    Formula(String),
}

/// Obsidian's `Ct(nl(id))`.
pub fn parse_property_id(id: &str) -> PropertyId {
    let full = to_full_property_id(id);
    match full.split_once('.') {
        Some(("file", name)) => PropertyId::File(name.to_string()),
        Some(("formula", name)) => PropertyId::Formula(name.to_string()),
        Some((_, name)) => PropertyId::Note(name.to_string()),
        None => PropertyId::Note(full),
    }
}

/// The id Obsidian would write for the note property `name`.
pub fn note_property_id(name: &str) -> String {
    short_property_id(&format!("note.{name}"))
}

#[cfg(test)]
mod tests {
    use super::super::yaml::{emit, load};
    use super::*;

    fn normalised(text: &str) -> String {
        emit(&normalise(&load(text).unwrap_or(Node::Null)))
    }

    #[test]
    fn property_ids_take_obsidian_short_form() {
        assert_eq!(short_property_id("note.Statut"), "Statut");
        assert_eq!(short_property_id("Statut"), "Statut");
        assert_eq!(short_property_id("note.file.size"), "note.file.size");
        assert_eq!(short_property_id("file.name"), "file.name");
        assert_eq!(short_property_id("file"), "file");
        assert_eq!(short_property_id("file.file"), "file");
        assert_eq!(short_property_id("note[\"Lu le\"]"), "note[\"Lu le\"]");
        assert_eq!(short_property_id("note."), "note.");
        assert_eq!(note_property_id("file"), "note.file");
        assert_eq!(note_property_id("note"), "note.note");
        assert_eq!(note_property_id("Lu le"), "Lu le");
        assert_eq!(note_property_id("formula.x"), "note.formula.x");
    }

    #[test]
    fn property_ids_parse_like_obsidian() {
        assert_eq!(
            parse_property_id("Statut"),
            PropertyId::Note("Statut".into())
        );
        assert_eq!(
            parse_property_id("note.Lu le"),
            PropertyId::Note("Lu le".into())
        );
        assert_eq!(
            parse_property_id("file.name"),
            PropertyId::File("name".into())
        );
        assert_eq!(parse_property_id("file"), PropertyId::File("file".into()));
        assert_eq!(
            parse_property_id("formula.x"),
            PropertyId::Formula("x".into())
        );
        assert_eq!(
            parse_property_id("note[\"Lu le\"]"),
            PropertyId::Note("note[\"Lu le\"]".into())
        );
    }

    #[test]
    fn top_level_keys_move_unknown_first() {
        let text = "views:\n  - type: table\n    name: A\nfilters: x\nzeta: 1\nformulas: {}\nsummaries:\n  s: y\npinkha:\n  id: 1\nnewItemFolder: F\n";
        assert_eq!(
            normalised(text),
            "zeta: 1\nsummaries:\n  s: y\npinkha:\n  id: 1\nfilters: x\nviews:\n  - type: table\n    name: A\nnewItemFolder: F\n"
        );
    }

    #[test]
    fn views_reorder_and_drop_invalid_parts() {
        let text = "views:\n  - pinkha_id: x\n    order: [note.A, B, file.name, 3]\n    name: V\n    sort:\n      - column: note.B\n        direction: DESC\n      - property: C\n        direction: up\n    groupBy:\n      property: note.A\n      direction: ASC\n    groupOrder: [a]\n    type: kanban\n    limit: 0\n    query: q\n    summaries:\n      note.A: Sum\n";
        assert_eq!(
            normalised(text),
            "views:\n  - type: kanban\n    name: V\n    groupBy:\n      property: A\n      direction: ASC\n    groupOrder:\n      - a\n    order:\n      - A\n      - B\n      - file.name\n      - \"3\"\n    sort:\n      - property: B\n        direction: DESC\n    summaries:\n      A: Sum\n    pinkha_id: x\n"
        );
    }

    #[test]
    fn group_order_goes_with_group_by() {
        let text = "views:\n  - type: table\n    name: V\n    groupOrder: [a]\n    limit: 5\n";
        assert_eq!(
            normalised(text),
            "views:\n  - type: table\n    name: V\n    limit: 5\n"
        );
    }

    #[test]
    fn properties_put_display_name_last_and_fold_display() {
        let text = "properties:\n  file.name:\n    displayName: Titre\n    width: 3\n  note.X: ~\n  note.Y: {}\ndisplay:\n  Z: Zed\n  file.name: Ignored\n";
        assert_eq!(
            normalised(text),
            "properties:\n  file.name:\n    width: 3\n    displayName: Titre\n  note.Z:\n    displayName: Zed\n"
        );
    }

    #[test]
    fn non_mappings_pass_through() {
        assert_eq!(normalise(&Node::Int(3)), Node::Int(3));
        let view_list = load("views: [3]\n").unwrap_or(Node::Null);
        assert_eq!(normalise(&view_list), view_list);
        assert!(!is_truthy(&Node::Float(0.0)));
        assert!(is_truthy(&Node::Int(2)));
        assert!(!is_truthy(&Node::Bool(false)));
    }
}
