//! The `.base` file of a book: schema, views and Pinkha's own data
//! (VAULT-FORMAT § 9.4, § 9.4 bis, § 15, § 17).
//!
//! Reading keeps the whole file in [`BaseExtras`]; writing starts from it,
//! replaces only what Pinkha owns, and keeps everything else — keys written
//! by Obsidian or by plugins, filters Pinkha cannot model, formulas it did
//! not write. A part whose meaning did not change (a view's sorts, filters,
//! type) is left exactly as it was written. The result then goes through
//! Obsidian's own normalisation ([`super::obsidian`]) and emitter
//! ([`super::yaml`]), so that opening the file in Obsidian changes nothing.

use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use super::error::VaultFormatError;
use super::expr::{self, ExprTarget, FilterExpr, Literal};
use super::obsidian::{self, PropertyId};
use super::yaml::{self, Node, map_remove, map_set};
use crate::domain::book::{
    Aggregate, Book, DateGranularity, DateGrouping, DateGroupingSource, Filter, FilterCondition,
    Order, Property, PropertyType, PropertyValue, ShownInLeaf, Sort, SortSource, View, ViewType,
};
use crate::domain::leaf::InlineText;

/// Rich text ↔ inline Markdown, for the book's title and description. The
/// leaf codec provides the real one; [`PlainInline`] ignores styles.
pub trait InlineMarkdown {
    fn markdown_of(&self, runs: &[InlineText]) -> String;
    fn runs_of(&self, markdown: &str) -> Vec<InlineText>;
}

/// Plain text: styles are dropped, the text is kept as is.
pub struct PlainInline;

impl InlineMarkdown for PlainInline {
    fn markdown_of(&self, runs: &[InlineText]) -> String {
        runs.iter().map(|r| r.content.as_str()).collect()
    }

    fn runs_of(&self, markdown: &str) -> Vec<InlineText> {
        plain_runs(markdown)
    }
}

fn plain_runs(text: &str) -> Vec<InlineText> {
    if text.is_empty() {
        vec![]
    } else {
        vec![InlineText {
            content: text.to_string(),
            styles: vec![],
        }]
    }
}

/// Columns of other books, for a rollup's `target` (named in the related
/// book, § 9.4 bis).
pub trait ForeignColumns {
    fn column_name(&self, book_id: Uuid, column_id: Uuid) -> Option<String>;
    fn column_id(&self, book_id: Uuid, name: &str) -> Option<Uuid>;
}

/// No other book known: rollup targets fall back to their id.
pub struct NoForeignColumns;

impl ForeignColumns for NoForeignColumns {
    fn column_name(&self, _book_id: Uuid, _column_id: Uuid) -> Option<String> {
        None
    }

    fn column_id(&self, _book_id: Uuid, _name: &str) -> Option<Uuid> {
        None
    }
}

/// The books the index knows.
impl ForeignColumns for Vec<Book> {
    fn column_name(&self, book_id: Uuid, column_id: Uuid) -> Option<String> {
        self.iter()
            .find(|b| b.id == book_id)?
            .properties
            .iter()
            .find(|p| p.id == column_id)
            .map(|p| p.name.clone())
    }

    fn column_id(&self, book_id: Uuid, name: &str) -> Option<Uuid> {
        Columns::new(&self.iter().find(|b| b.id == book_id)?.properties)
            .by_name(name)
            .map(|p| p.id)
    }
}

/// What the codec needs besides the book.
pub struct BaseContext<'a> {
    /// The book's folder, relative to the vault, with `/` separators. The
    /// rows are the `.md` files directly in it (`file.folder`, § 9.1).
    pub folder: &'a str,
    pub inline: &'a dyn InlineMarkdown,
    pub foreign: &'a dyn ForeignColumns,
}

impl<'a> BaseContext<'a> {
    pub fn new(folder: &'a str) -> Self {
        Self {
            folder,
            inline: &PlainInline,
            foreign: &NoForeignColumns,
        }
    }

    pub fn with_inline(mut self, inline: &'a dyn InlineMarkdown) -> Self {
        self.inline = inline;
        self
    }

    pub fn with_foreign(mut self, foreign: &'a dyn ForeignColumns) -> Self {
        self.foreign = foreign;
        self
    }

    fn folder_name(&self) -> &str {
        self.folder.rsplit('/').next().unwrap_or(self.folder)
    }
}

/// The `.base` as read: everything the [`Book`] does not carry, kept for the
/// next write.
#[derive(Debug, Clone, PartialEq)]
pub struct BaseExtras {
    pub(crate) tree: Node,
}

impl Default for BaseExtras {
    fn default() -> Self {
        Self {
            tree: Node::Map(vec![]),
        }
    }
}

impl BaseExtras {
    /// Reads a `.base`; fails on invalid YAML and on a base that is not
    /// Pinkha's (no `pinkha:` mapping).
    pub fn from_text(text: &str) -> Result<Self, VaultFormatError> {
        let tree = yaml::load(text)?;
        if tree.get("pinkha").and_then(Node::as_map).is_none() {
            return Err(VaultFormatError::NotPinkhaBase);
        }
        Ok(Self { tree })
    }

    /// Columns in the middle of a rename (`renamed_from`, § 9.7): column id
    /// and the old name some rows may still carry.
    pub fn pending_renames(&self) -> Vec<(Uuid, String)> {
        let pinkha = self.tree.get("pinkha");
        // Entries without an `id` get a provisional one from the book's;
        // the entries a rename marks always carry theirs.
        let book_id = pinkha
            .and_then(|p| p.get("id"))
            .and_then(uuid_of)
            .unwrap_or(Uuid::nil());
        schema_entries(pinkha, book_id)
            .into_iter()
            .filter_map(|(id, entry)| Some((id, entry.get("renamed_from")?.scalar_text()?)))
            .collect()
    }

    /// Records that `column` was called `old_name` until now.
    pub(crate) fn set_renamed_from(&mut self, column: Uuid, old_name: &str) {
        let Node::Map(root) = &mut self.tree else {
            return;
        };
        if !root
            .iter()
            .any(|(k, v)| k == "pinkha" && v.as_map().is_some())
        {
            map_set(root, "pinkha", Node::Map(vec![]));
        }
        let Some((_, Node::Map(pinkha))) = root.iter_mut().find(|(k, _)| k == "pinkha") else {
            return;
        };
        if !pinkha
            .iter()
            .any(|(k, v)| k == "schema" && v.as_seq().is_some())
        {
            map_set(pinkha, "schema", Node::Seq(vec![]));
        }
        let Some((_, Node::Seq(schema))) = pinkha.iter_mut().find(|(k, _)| k == "schema") else {
            return;
        };
        let wanted = Node::str(column.to_string());
        match schema.iter_mut().find(|e| e.get("id") == Some(&wanted)) {
            Some(Node::Map(entry)) => {
                if !entry.iter().any(|(k, _)| k == "renamed_from") {
                    map_set(entry, "renamed_from", Node::str(old_name));
                }
            }
            _ => schema.push(Node::Map(vec![
                ("id".into(), wanted),
                ("renamed_from".into(), Node::str(old_name)),
            ])),
        }
    }

    /// The rename of `column` is finished: no row carries the old name.
    pub fn clear_renamed_from(&mut self, column: Uuid) {
        let wanted = Node::str(column.to_string());
        let Node::Map(root) = &mut self.tree else {
            return;
        };
        let Some((_, Node::Map(pinkha))) = root.iter_mut().find(|(k, _)| k == "pinkha") else {
            return;
        };
        let Some((_, Node::Seq(schema))) = pinkha.iter_mut().find(|(k, _)| k == "schema") else {
            return;
        };
        for entry in schema.iter_mut() {
            if entry.get("id") != Some(&wanted) {
                continue;
            }
            if let Node::Map(fields) = entry {
                map_remove(fields, "renamed_from");
            }
        }
    }
}

/// A `.base` read into the model.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedBase {
    /// The book, without rows (they are the leaves of the folder).
    pub book: Book,
    pub extras: BaseExtras,
}

/// Reads a `.base`, in Pinkha's form or in Obsidian's.
pub fn parse_base(text: &str, ctx: &BaseContext) -> Result<ParsedBase, VaultFormatError> {
    let extras = BaseExtras::from_text(text)?;
    let book = read_book(&extras.tree, ctx)?;
    Ok(ParsedBase { book, extras })
}

/// Writes a `.base` in Obsidian's normalised form. `extras` is what the file
/// held when it was read; `None` for a new book.
pub fn write_base(book: &Book, ctx: &BaseContext, extras: Option<&BaseExtras>) -> String {
    yaml::emit(&obsidian::normalise(&build_tree(book, ctx, extras)))
}

// ---------------------------------------------------------------------------
// Identity
// ---------------------------------------------------------------------------

/// Namespace of the provisional ids of vault items Pinkha has not written an
/// id into yet (§ 5.2).
const PROVISIONAL_NAMESPACE: Uuid = Uuid::from_u128(0x6f1c_9a5e_2b7d_4c3e_8a41_5d0e_7b92_c3f8);

fn provisional_book_id(folder: &str) -> Uuid {
    Uuid::new_v5(&PROVISIONAL_NAMESPACE, format!("book:{folder}").as_bytes())
}

fn provisional_column_id(book_id: Uuid, name: &str) -> Uuid {
    Uuid::new_v5(&book_id, format!("column:{name}").as_bytes())
}

/// `occurrence`: how many earlier views have the same name.
fn provisional_view_id(book_id: Uuid, name: &str, occurrence: usize) -> Uuid {
    Uuid::new_v5(&book_id, format!("view:{occurrence}:{name}").as_bytes())
}

fn uuid_of(node: &Node) -> Option<Uuid> {
    node.as_str().and_then(|s| Uuid::parse_str(s.trim()).ok())
}

fn read_uuid(node: &Node, path: &str) -> Result<Uuid, VaultFormatError> {
    uuid_of(node).ok_or_else(|| VaultFormatError::invalid(path, "not a UUID"))
}

/// The ids of a list of views, with each view's name occurrence.
fn view_ids(views: &[Node], book_id: Uuid) -> Vec<(Uuid, &Node)> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    views
        .iter()
        .map(|view| {
            let name = view
                .get("name")
                .and_then(Node::scalar_text)
                .unwrap_or_default();
            let occurrence = seen.entry(name.clone()).or_insert(0);
            let provisional = provisional_view_id(book_id, &name, *occurrence);
            *occurrence += 1;
            let id = view
                .get("pinkha_id")
                .and_then(uuid_of)
                .unwrap_or(provisional);
            (id, view)
        })
        .collect()
}

fn schema_entries(pinkha: Option<&Node>, book_id: Uuid) -> Vec<(Uuid, &Node)> {
    pinkha
        .and_then(|p| p.get("schema"))
        .and_then(Node::as_seq)
        .unwrap_or(&[])
        .iter()
        .filter_map(|entry| {
            let id = match entry.get("id") {
                Some(id) => uuid_of(id)?,
                None => provisional_column_id(book_id, &entry.get("name")?.scalar_text()?),
            };
            Some((id, entry))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Columns
// ---------------------------------------------------------------------------

/// Name and id lookups over a book's columns.
struct Columns<'b> {
    properties: &'b [Property],
}

impl<'b> Columns<'b> {
    fn new(properties: &'b [Property]) -> Self {
        Self { properties }
    }

    /// By exact name, then case-insensitively (Obsidian's property names
    /// ignore case).
    fn by_name(&self, name: &str) -> Option<&'b Property> {
        self.properties.iter().find(|p| p.name == name).or_else(|| {
            let folded = name.to_lowercase();
            self.properties
                .iter()
                .find(|p| p.name.to_lowercase() == folded)
        })
    }

    fn by_id(&self, id: Uuid) -> Option<&'b Property> {
        self.properties.iter().find(|p| p.id == id)
    }

    fn title(&self) -> Option<&'b Property> {
        self.properties
            .iter()
            .find(|p| p.type_ == PropertyType::Title)
    }

    /// A column named `text`, or whose id `text` is (the fallback Pinkha
    /// writes for a reference to no column).
    fn find(&self, text: &str) -> Option<Uuid> {
        self.by_name(text)
            .map(|p| p.id)
            .or_else(|| Uuid::parse_str(text.trim()).ok())
    }

    /// Like [`Self::find`], with a provisional id for an unknown name, so a
    /// structural reference (kanban group, calendar date) survives.
    fn resolve(&self, book_id: Uuid, text: &str) -> Uuid {
        self.find(text)
            .unwrap_or_else(|| provisional_column_id(book_id, text))
    }

    /// The name a `pinkha_*` key uses for a column: its name, or its id when
    /// it is not a column of this book.
    fn reference_name(&self, id: Uuid) -> String {
        self.by_id(id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| id.to_string())
    }

    /// The Obsidian property id of a column: `file.name` for the Title.
    fn property_ref(&self, id: Uuid) -> String {
        match self.by_id(id) {
            Some(p) if p.type_ == PropertyType::Title => "file.name".to_string(),
            Some(p) => obsidian::note_property_id(&p.name),
            None => id.to_string(),
        }
    }

    /// The column an Obsidian property id designates, if any.
    fn target(&self, property_id: &str) -> Option<Uuid> {
        match obsidian::parse_property_id(property_id) {
            PropertyId::Note(name) => self.find(&name),
            PropertyId::File(name) if name == "name" => self.title().map(|p| p.id),
            PropertyId::File(_) | PropertyId::Formula(_) => None,
        }
    }

    fn expr_target(&self, id: Uuid) -> ExprTarget {
        match self.by_id(id) {
            Some(p) if p.type_ == PropertyType::Title => ExprTarget::FileName,
            Some(p) => ExprTarget::Note(p.name.clone()),
            None => ExprTarget::Note(id.to_string()),
        }
    }

    /// The book a rollup's target column lives in.
    fn rollup_target_book(&self, relation: Uuid) -> Uuid {
        match self.by_id(relation).map(|p| &p.type_) {
            Some(PropertyType::Relation { book_id }) => *book_id,
            _ => Uuid::nil(),
        }
    }
}

fn type_name(t: &PropertyType) -> &'static str {
    match t {
        PropertyType::Title => "title",
        PropertyType::Text => "text",
        PropertyType::Number => "number",
        PropertyType::Selection(_) => "selection",
        PropertyType::SelectionMultiple(_) => "selection_multiple",
        PropertyType::Date => "date",
        PropertyType::Checkbox => "checkbox",
        PropertyType::Url => "url",
        PropertyType::Relation { .. } => "relation",
        PropertyType::Rollup { .. } => "rollup",
    }
}

fn aggregate_name(a: &Aggregate) -> &'static str {
    match a {
        Aggregate::Count => "count",
        Aggregate::Sum => "sum",
        Aggregate::Average => "average",
        Aggregate::Min => "min",
        Aggregate::Max => "max",
    }
}

fn read_aggregate(name: &str) -> Option<Aggregate> {
    Some(match name {
        "count" => Aggregate::Count,
        "sum" => Aggregate::Sum,
        "average" => Aggregate::Average,
        "min" => Aggregate::Min,
        "max" => Aggregate::Max,
        _ => return None,
    })
}

fn is_count_rollup(p: &Property) -> bool {
    matches!(
        p.type_,
        PropertyType::Rollup {
            aggregate: Aggregate::Count,
            ..
        }
    )
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

fn text_of(node: Option<&Node>) -> Option<String> {
    node.and_then(Node::scalar_text).filter(|s| !s.is_empty())
}

fn read_book(tree: &Node, ctx: &BaseContext) -> Result<Book, VaultFormatError> {
    let pinkha = tree
        .get("pinkha")
        .filter(|p| p.as_map().is_some())
        .ok_or(VaultFormatError::NotPinkhaBase)?;
    let id = match pinkha.get("id") {
        None | Some(Node::Null) => provisional_book_id(ctx.folder),
        Some(node) => read_uuid(node, "pinkha.id")?,
    };
    let properties = read_schema(tree, pinkha, id, ctx)?;
    let columns = Columns::new(&properties);
    let title = match pinkha.get("title").and_then(Node::scalar_text) {
        Some(markdown) => ctx.inline.runs_of(&markdown),
        None => plain_runs(ctx.folder_name()),
    };
    let description = text_of(pinkha.get("description"))
        .map(|d| ctx.inline.runs_of(&d))
        .unwrap_or_default();
    let published_at_source =
        text_of(pinkha.get("published_from")).map(|name| columns.resolve(id, &name));
    let views = match tree.get("views") {
        None | Some(Node::Null) => vec![],
        Some(Node::Seq(views)) => view_ids(views, id)
            .into_iter()
            .map(|(view_id, node)| read_view(node, view_id, id, &columns))
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(VaultFormatError::invalid("views", "not a list")),
    };
    Ok(Book {
        id,
        title,
        cover: text_of(pinkha.get("cover")),
        icon: text_of(pinkha.get("icon")),
        description,
        locked: pinkha.get("locked") == Some(&Node::Bool(true)),
        published_at_source,
        properties,
        entries: vec![],
        views,
        created_at: text_of(pinkha.get("created")),
        notion_id: text_of(pinkha.get("notion_id")),
        manual_order: match pinkha.get("order") {
            Some(Node::Int(order)) => i32::try_from(*order).ok(),
            _ => None,
        },
        // Lenient: a hand-edited or stale id only loses the memory of the
        // last view, the book then opens on its default one.
        active_view_id: text_of(pinkha.get("active_view"))
            .and_then(|id| Uuid::parse_str(id.trim()).ok()),
        // Lenient too: an unreadable link only ends the chain here (§ 23).
        next_book_id: pinkha.get("next_book").and_then(uuid_of),
        hides_properties_in_leaves: pinkha.get("hides_properties_in_leaves")
            == Some(&Node::Bool(true)),
    })
}

fn read_schema(
    tree: &Node,
    pinkha: &Node,
    book_id: Uuid,
    ctx: &BaseContext,
) -> Result<Vec<Property>, VaultFormatError> {
    let entries = match pinkha.get("schema") {
        None | Some(Node::Null) => return Ok(vec![]),
        Some(Node::Seq(entries)) => entries,
        Some(_) => return Err(VaultFormatError::invalid("pinkha.schema", "not a list")),
    };
    let display_name = |property_id: &str| {
        tree.get("properties")
            .and_then(|p| p.get(property_id))
            .and_then(|p| p.get("displayName"))
            .and_then(Node::scalar_text)
            .filter(|n| !n.is_empty())
    };
    // First pass: names, ids and every type but the rollup's references.
    let mut properties = Vec::with_capacity(entries.len());
    for (i, entry) in entries.iter().enumerate() {
        let path = format!("pinkha.schema[{i}]");
        let name = text_of(entry.get("name"))
            .ok_or_else(|| VaultFormatError::invalid(format!("{path}.name"), "missing"))?;
        let id = match entry.get("id") {
            None | Some(Node::Null) => provisional_column_id(book_id, &name),
            Some(node) => read_uuid(node, &format!("{path}.id"))?,
        };
        let options = || -> Vec<String> {
            entry
                .get("options")
                .and_then(Node::as_seq)
                .map(|items| items.iter().filter_map(Node::scalar_text).collect())
                .unwrap_or_default()
        };
        let type_ = match entry.get("type").and_then(Node::as_str) {
            Some("title") => PropertyType::Title,
            Some("text") => PropertyType::Text,
            Some("number") => PropertyType::Number,
            Some("selection") => PropertyType::Selection(options()),
            Some("selection_multiple") => PropertyType::SelectionMultiple(options()),
            Some("date") => PropertyType::Date,
            Some("checkbox") => PropertyType::Checkbox,
            Some("url") => PropertyType::Url,
            Some("relation") => PropertyType::Relation {
                book_id: entry
                    .get("book")
                    .map(|b| read_uuid(b, &format!("{path}.book")))
                    .transpose()?
                    .ok_or_else(|| VaultFormatError::invalid(format!("{path}.book"), "missing"))?,
            },
            Some("rollup") => PropertyType::Rollup {
                relation_prop_id: Uuid::nil(),
                target_prop_id: Uuid::nil(),
                aggregate: entry
                    .get("aggregate")
                    .and_then(Node::as_str)
                    .and_then(read_aggregate)
                    .ok_or_else(|| {
                        VaultFormatError::invalid(format!("{path}.aggregate"), "unknown aggregate")
                    })?,
            },
            _ => {
                return Err(VaultFormatError::invalid(
                    format!("{path}.type"),
                    "unknown type",
                ));
            }
        };
        // A header renamed in Obsidian's interface wins over the schema.
        let shown = match &type_ {
            PropertyType::Title => display_name("file.name"),
            PropertyType::Rollup {
                aggregate: Aggregate::Count,
                ..
            } => text_of(entry.get("formula")).and_then(|f| display_name(&format!("formula.{f}"))),
            _ => None,
        };
        properties.push(Property {
            id,
            name: shown.unwrap_or(name),
            type_,
            in_leaf: match entry.get("in_leaf").and_then(Node::as_str) {
                Some("always") => ShownInLeaf::Always,
                Some("never") => ShownInLeaf::Never,
                _ => ShownInLeaf::WhenFilled,
            },
            option_colors: entry
                .get("option_colors")
                .and_then(Node::as_map)
                .unwrap_or_default()
                .iter()
                .filter_map(|(option, color)| Some((option.clone(), color.scalar_text()?)))
                .collect(),
        });
    }
    // Second pass: a rollup names its relation column here and its target
    // column in the related book.
    let resolved: Vec<(usize, Uuid, Uuid)> = {
        let columns = Columns::new(&properties);
        entries
            .iter()
            .enumerate()
            .filter(|(i, _)| matches!(properties[*i].type_, PropertyType::Rollup { .. }))
            .map(|(i, entry)| {
                let relation = text_of(entry.get("relation"))
                    .map(|r| columns.resolve(book_id, &r))
                    .unwrap_or(Uuid::nil());
                let target_book = columns.rollup_target_book(relation);
                let target = text_of(entry.get("target"))
                    .map(|t| resolve_target(ctx, target_book, &t))
                    .unwrap_or(Uuid::nil());
                (i, relation, target)
            })
            .collect()
    };
    for (i, relation, target) in resolved {
        if let PropertyType::Rollup {
            relation_prop_id,
            target_prop_id,
            ..
        } = &mut properties[i].type_
        {
            *relation_prop_id = relation;
            *target_prop_id = target;
        }
    }
    Ok(properties)
}

fn resolve_target(ctx: &BaseContext, target_book: Uuid, text: &str) -> Uuid {
    ctx.foreign
        .column_id(target_book, text)
        .or_else(|| Uuid::parse_str(text.trim()).ok())
        .unwrap_or_else(|| provisional_column_id(target_book, text))
}

/// The parts of a view Pinkha models.
struct ViewParts {
    type_: ViewType,
    filters: Vec<Filter>,
    sorts: Vec<Sort>,
    date_grouping: Option<DateGrouping>,
}

fn read_view(
    node: &Node,
    id: Uuid,
    book_id: Uuid,
    columns: &Columns,
) -> Result<View, VaultFormatError> {
    let name = node
        .get("name")
        .and_then(Node::scalar_text)
        .ok_or_else(|| VaultFormatError::invalid("views[].name", "missing"))?;
    let parts = read_view_parts(node, book_id, columns);
    Ok(View {
        id,
        name,
        type_: parts.type_,
        filters: parts.filters,
        sorts: parts.sorts,
        date_grouping: parts.date_grouping,
    })
}

fn read_view_parts(node: &Node, book_id: Uuid, columns: &Columns) -> ViewParts {
    ViewParts {
        type_: read_view_type(node, book_id, columns),
        filters: read_filters(node.get("filters"), columns).modelled,
        sorts: read_sorts(node, columns),
        date_grouping: read_date_grouping(node.get("pinkha_date_grouping"), book_id, columns),
    }
}

fn read_view_type(node: &Node, book_id: Uuid, columns: &Columns) -> ViewType {
    let type_ = node.get_str("type").unwrap_or("table");
    let calendar = node.get_str("pinkha_view") == Some("calendar") || type_ == "calendar";
    if let (true, Some(date)) = (calendar, text_of(node.get("pinkha_date"))) {
        return ViewType::Calendar {
            property_id: columns.resolve(book_id, &date),
        };
    }
    match type_ {
        "list" => ViewType::List,
        "cards" => ViewType::Gallery,
        "kanban" => {
            let group = node
                .get("groupBy")
                .and_then(|g| g.get("property"))
                .and_then(Node::scalar_text);
            let group_by = group.and_then(|g| match obsidian::parse_property_id(&g) {
                PropertyId::Note(name) => Some(columns.resolve(book_id, &name)),
                PropertyId::File(name) if name == "name" => columns.title().map(|p| p.id),
                _ => None,
            });
            match group_by {
                Some(group_by) => ViewType::Kanban { group_by },
                None => ViewType::Table,
            }
        }
        _ => ViewType::Table,
    }
}

/// A view's `filters`, split into what Pinkha models and what it keeps.
struct ReadFilters {
    modelled: Vec<Filter>,
    /// Items of the `and:` list Pinkha cannot model, in order.
    kept: Vec<Node>,
    /// A `filters` value of another shape (`or:`, `not:`), kept whole.
    other: Option<Node>,
}

fn read_filters(node: Option<&Node>, columns: &Columns) -> ReadFilters {
    let mut read = ReadFilters {
        modelled: vec![],
        kept: vec![],
        other: None,
    };
    let items: Vec<&Node> = match node {
        None | Some(Node::Null) => return read,
        Some(single @ Node::Str(_)) => vec![single],
        Some(Node::Map(entries)) if entries.len() == 1 && entries[0].0 == "and" => {
            match &entries[0].1 {
                Node::Seq(items) => items.iter().collect(),
                _ => {
                    read.other = node.cloned();
                    return read;
                }
            }
        }
        Some(other) => {
            read.other = Some(other.clone());
            return read;
        }
    };
    for item in items {
        match item.as_str().and_then(|e| model_filter(e, columns)) {
            Some(filter) => read.modelled.push(filter),
            None => read.kept.push(item.clone()),
        }
    }
    read
}

fn model_filter(expression: &str, columns: &Columns) -> Option<Filter> {
    let column = |target: &ExprTarget| match target {
        ExprTarget::FileName => columns.title(),
        ExprTarget::Note(name) => columns.find(name).and_then(|id| columns.by_id(id)),
    };
    let (target, condition) = match expr::parse_filter(expression)? {
        FilterExpr::Equal(target, literal) => {
            let property = column(&target)?;
            let value = literal_value(&literal, &property.type_)?;
            (target, FilterCondition::Equal(value))
        }
        FilterExpr::Contains(target, needle) => (target, FilterCondition::Contains(needle)),
        FilterExpr::IsEmpty(target) => (target, FilterCondition::IsEmpty),
        FilterExpr::IsFilled(target) => (target, FilterCondition::IsFilled),
    };
    let property_id = match column(&target) {
        Some(p) => p.id,
        // A filter on an id Pinkha wrote for a column it no longer has.
        None => match &target {
            ExprTarget::Note(name) => Uuid::parse_str(name).ok()?,
            ExprTarget::FileName => return None,
        },
    };
    Some(Filter {
        property_id,
        condition,
    })
}

fn literal_value(literal: &Literal, type_: &PropertyType) -> Option<PropertyValue> {
    Some(match literal {
        Literal::Str(s) => match type_ {
            PropertyType::Selection(_) => PropertyValue::Selection(Some(s.clone())),
            PropertyType::Url => PropertyValue::Url(s.clone()),
            PropertyType::Date => PropertyValue::Date(s.clone()),
            PropertyType::Title => PropertyValue::Title(plain_runs(s)),
            _ => PropertyValue::Text(s.clone()),
        },
        Literal::Num(n) => PropertyValue::Number(*n),
        Literal::Bool(b) => PropertyValue::Checkbox(*b),
        Literal::Null => PropertyValue::Empty,
        Literal::List(items) => {
            let strings: Option<Vec<String>> = items
                .iter()
                .map(|i| match i {
                    Literal::Str(s) => Some(s.clone()),
                    _ => None,
                })
                .collect();
            let strings = strings?;
            match type_ {
                PropertyType::Relation { .. } => PropertyValue::Relation(
                    strings
                        .iter()
                        .map(|s| Uuid::parse_str(s).ok())
                        .collect::<Option<_>>()?,
                ),
                _ => PropertyValue::SelectionMultiple(strings),
            }
        }
    })
}

fn value_literal(value: &PropertyValue) -> Option<Literal> {
    Some(match value {
        PropertyValue::Text(s) | PropertyValue::Url(s) | PropertyValue::Date(s) => {
            Literal::Str(s.clone())
        }
        PropertyValue::Selection(Some(s)) => Literal::Str(s.clone()),
        PropertyValue::Selection(None) | PropertyValue::Empty => Literal::Null,
        PropertyValue::Title(runs) => {
            Literal::Str(runs.iter().map(|r| r.content.as_str()).collect())
        }
        PropertyValue::Number(n) if n.is_finite() => Literal::Num(*n),
        PropertyValue::Number(_) => return None,
        PropertyValue::Checkbox(b) => Literal::Bool(*b),
        PropertyValue::SelectionMultiple(items) => {
            Literal::List(items.iter().map(|s| Literal::Str(s.clone())).collect())
        }
        PropertyValue::Relation(ids) => {
            Literal::List(ids.iter().map(|id| Literal::Str(id.to_string())).collect())
        }
    })
}

fn read_direction(node: &Node) -> Option<Order> {
    match node.get_str("direction")? {
        "ASC" => Some(Order::Ascending),
        "DESC" => Some(Order::Descending),
        _ => None,
    }
}

/// Native `sort:` for column sorts; `pinkha_sort` when a sort uses a source
/// only Pinkha knows. When both exist and the native one no longer matches
/// the column sorts of `pinkha_sort`, the sort was changed in Obsidian, and
/// the native one wins.
fn read_sorts(node: &Node, columns: &Columns) -> Vec<Sort> {
    let native: Option<Vec<Sort>> = node.get("sort").and_then(Node::as_seq).map(|entries| {
        entries
            .iter()
            .filter_map(|entry| {
                let property = entry
                    .get_str("column")
                    .filter(|c| !c.is_empty())
                    .or_else(|| entry.get_str("property"))?;
                Some(Sort::by_property(
                    columns.target(property)?,
                    read_direction(entry)?,
                ))
            })
            .collect()
    });
    let pinkha: Option<Vec<Sort>> = node
        .get("pinkha_sort")
        .and_then(Node::as_seq)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|e| read_pinkha_sort(e, columns))
                .collect()
        });
    match (native, pinkha) {
        (None, None) => vec![],
        (Some(native), None) => native,
        (None, Some(pinkha)) => pinkha,
        (Some(native), Some(pinkha)) => {
            let column_sorts: Vec<Sort> = pinkha
                .iter()
                .filter(|s| s.source == SortSource::Property)
                .cloned()
                .collect();
            if column_sorts == native {
                pinkha
            } else {
                native
            }
        }
    }
}

fn read_pinkha_sort(entry: &Node, columns: &Columns) -> Option<Sort> {
    let order = match entry.get_str("order") {
        Some("descending") => Order::Descending,
        Some("ascending") | None => Order::Ascending,
        Some(_) => return None,
    };
    let property = || text_of(entry.get("property")).and_then(|p| columns.find(&p));
    Some(match entry.get_str("source").unwrap_or("property") {
        "property" => Sort::by_property(property()?, order),
        "manual_then_created" => Sort::manual_then_creation(property()?, order),
        "created" => Sort::by_creation(order),
        "published" => Sort::by_published(order),
        _ => return None,
    })
}

fn read_date_grouping(
    node: Option<&Node>,
    book_id: Uuid,
    columns: &Columns,
) -> Option<DateGrouping> {
    let node = node?;
    let source = match text_of(node.get("source"))?.as_str() {
        "created" => DateGroupingSource::Created,
        "published" => DateGroupingSource::Published,
        name => DateGroupingSource::Property(columns.resolve(book_id, name)),
    };
    let granularity = match node.get_str("granularity")? {
        "year" => DateGranularity::Year,
        "month" => DateGranularity::Month,
        "year_month" => DateGranularity::YearMonth,
        "day" => DateGranularity::Day,
        _ => return None,
    };
    Some(DateGrouping {
        source,
        granularity,
        ascending: node.get("ascending") == Some(&Node::Bool(true)),
    })
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

/// What a write does to one key Pinkha owns.
enum Owned {
    /// Leave it as written (its meaning did not change).
    Keep,
    Remove,
    Set(Node),
}

impl From<Option<Node>> for Owned {
    fn from(value: Option<Node>) -> Self {
        match value {
            Some(node) => Owned::Set(node),
            None => Owned::Remove,
        }
    }
}

/// Applies the owned keys to a mapping, in place. A new key goes right
/// after the owned key before it (or before the one after it), so a
/// mapping Pinkha writes from scratch has its keys in `owned` order, and
/// keys it does not own keep their place.
fn merge_owned(entries: &mut Vec<(String, Node)>, owned: Vec<(&str, Owned)>) {
    let keys: Vec<&str> = owned.iter().map(|(k, _)| *k).collect();
    for (i, (key, action)) in owned.into_iter().enumerate() {
        match action {
            Owned::Keep => {}
            Owned::Remove => map_remove(entries, key),
            Owned::Set(value) => {
                if let Some(slot) = entries.iter_mut().find(|(k, _)| k == key) {
                    slot.1 = value;
                    continue;
                }
                let position = |k: &&str| entries.iter().position(|(e, _)| e == *k);
                let at = keys[..i]
                    .iter()
                    .rev()
                    .find_map(position)
                    .map(|p| p + 1)
                    .or_else(|| keys[i + 1..].iter().find_map(position))
                    .unwrap_or(entries.len());
                entries.insert(at, (key.to_string(), value));
            }
        }
    }
}

fn str_if(condition: bool, value: impl Into<String>) -> Option<Node> {
    condition.then(|| Node::str(value))
}

fn non_empty(value: &Option<String>) -> Option<Node> {
    value.as_ref().filter(|v| !v.is_empty()).map(Node::str)
}

/// Formula names of the `Count` rollups (O11-B).
struct Formulas {
    /// Rollup column → formula name, for this write.
    names: HashMap<Uuid, String>,
    /// Formula names the file's schema gave to Pinkha's rollups.
    previously_owned: HashMap<String, Uuid>,
}

impl Formulas {
    fn assign(book: &Book, existing: Option<&Node>) -> Self {
        let pinkha = existing.and_then(|t| t.get("pinkha"));
        let previously_owned: HashMap<String, Uuid> = schema_entries(pinkha, book.id)
            .into_iter()
            .filter_map(|(id, entry)| Some((text_of(entry.get("formula"))?, id)))
            .collect();
        let mut taken: HashSet<String> = existing
            .and_then(|t| t.get("formulas"))
            .and_then(Node::as_map)
            .map(|m| m.iter().map(|(k, _)| k.clone()).collect())
            .unwrap_or_default();
        let mut names = HashMap::new();
        for property in book.properties.iter().filter(|p| is_count_rollup(p)) {
            let kept = previously_owned
                .iter()
                .find(|(_, id)| **id == property.id)
                .map(|(name, _)| name.clone());
            let name = kept.unwrap_or_else(|| {
                let base = formula_slug(&property.name);
                let mut candidate = base.clone();
                let mut n = 2;
                while taken.contains(&candidate) {
                    candidate = format!("{base}_{n}");
                    n += 1;
                }
                candidate
            });
            taken.insert(name.clone());
            names.insert(property.id, name);
        }
        Self {
            names,
            previously_owned,
        }
    }

    fn is_stale(&self, name: &str) -> bool {
        self.previously_owned.contains_key(name) && !self.names.values().any(|n| n == name)
    }
}

/// `Nombre d'auteurs` → `nombre_d_auteurs`.
fn formula_slug(name: &str) -> String {
    let mut slug = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('_') {
            slug.push('_');
        }
    }
    let slug = slug.trim_matches('_').to_string();
    if slug.is_empty() {
        "rollup".to_string()
    } else {
        slug
    }
}

fn build_tree(book: &Book, ctx: &BaseContext, extras: Option<&BaseExtras>) -> Node {
    let existing = extras.map(|e| &e.tree);
    let old_book = existing.and_then(|tree| read_book(tree, ctx).ok());
    let old_columns = old_book.as_ref().map(|b| Columns::new(&b.properties));
    let columns = Columns::new(&book.properties);
    let formulas = Formulas::assign(book, existing);
    let section = |key: &str| existing.and_then(|t| t.get(key));

    let mut root: Vec<(String, Node)> = existing
        .and_then(Node::as_map)
        .map(<[_]>::to_vec)
        .unwrap_or_default();
    let pinkha = write_pinkha(book, ctx, section("pinkha"), &columns, &formulas);
    let filters = write_folder_filter(ctx.folder, section("filters"));
    let formula_section = write_formulas(book, section("formulas"), &columns, &formulas);
    let properties = write_properties(book, section("properties"), &columns, &formulas);
    let views = write_views(
        book,
        section("views").and_then(Node::as_seq).unwrap_or(&[]),
        &columns,
        old_columns.as_ref(),
        &formulas,
    );
    merge_owned(
        &mut root,
        vec![
            ("pinkha", Owned::Set(pinkha)),
            ("filters", Owned::Set(filters)),
            ("formulas", formula_section.into()),
            ("properties", properties.into()),
            ("views", Owned::Set(views)),
        ],
    );
    Node::Map(root)
}

fn write_pinkha(
    book: &Book,
    ctx: &BaseContext,
    existing: Option<&Node>,
    columns: &Columns,
    formulas: &Formulas,
) -> Node {
    let mut entries = existing
        .and_then(Node::as_map)
        .map(<[_]>::to_vec)
        .unwrap_or_default();
    // A provisional id is not written, but one the file states is kept:
    // another book's link to this one relies on it (§ 23).
    let states_its_id = existing
        .and_then(|p| p.get("id"))
        .and_then(uuid_of)
        .is_some_and(|id| id == book.id);
    let title = ctx.inline.markdown_of(&book.title);
    let description = ctx.inline.markdown_of(&book.description);
    let schema = write_schema(book, ctx, existing, columns, formulas);
    merge_owned(
        &mut entries,
        vec![
            (
                "id",
                str_if(
                    states_its_id || book.id != provisional_book_id(ctx.folder),
                    book.id.to_string(),
                )
                .into(),
            ),
            ("title", str_if(title != ctx.folder_name(), title).into()),
            ("icon", non_empty(&book.icon).into()),
            ("cover", non_empty(&book.cover).into()),
            (
                "description",
                str_if(!description.is_empty(), description).into(),
            ),
            ("locked", book.locked.then_some(Node::Bool(true)).into()),
            ("created", non_empty(&book.created_at).into()),
            (
                "published_from",
                book.published_at_source
                    .map(|id| Node::str(columns.reference_name(id)))
                    .into(),
            ),
            ("notion_id", non_empty(&book.notion_id).into()),
            (
                "order",
                book.manual_order.map(|o| Node::Int(i64::from(o))).into(),
            ),
            (
                "active_view",
                book.active_view_id
                    .map(|id| Node::str(id.to_string()))
                    .into(),
            ),
            (
                "next_book",
                book.next_book_id.map(|id| Node::str(id.to_string())).into(),
            ),
            (
                "hides_properties_in_leaves",
                book.hides_properties_in_leaves
                    .then_some(Node::Bool(true))
                    .into(),
            ),
            (
                "schema",
                (!schema.is_empty()).then_some(Node::Seq(schema)).into(),
            ),
        ],
    );
    Node::Map(entries)
}

fn write_schema(
    book: &Book,
    ctx: &BaseContext,
    existing_pinkha: Option<&Node>,
    columns: &Columns,
    formulas: &Formulas,
) -> Vec<Node> {
    let existing = schema_entries(existing_pinkha, book.id);
    book.properties
        .iter()
        .map(|p| {
            let previous = existing.iter().find(|(id, _)| *id == p.id).map(|(_, e)| *e);
            let mut entry = previous
                .and_then(Node::as_map)
                .map(<[_]>::to_vec)
                .unwrap_or_default();
            let options = match &p.type_ {
                PropertyType::Selection(o) | PropertyType::SelectionMultiple(o)
                    if !o.is_empty() =>
                {
                    Some(Node::Seq(o.iter().map(Node::str).collect()))
                }
                _ => None,
            };
            let option_colors = (!p.option_colors.is_empty()).then(|| {
                Node::Map(
                    p.option_colors
                        .iter()
                        .map(|(option, color)| (option.clone(), Node::str(color)))
                        .collect(),
                )
            });
            let mut relation = None;
            let mut target = None;
            let mut aggregate = None;
            if let PropertyType::Rollup {
                relation_prop_id,
                target_prop_id,
                aggregate: a,
            } = &p.type_
            {
                relation = Some(Node::str(columns.reference_name(*relation_prop_id)));
                let target_book = columns.rollup_target_book(*relation_prop_id);
                let written = previous
                    .and_then(|e| text_of(e.get("target")))
                    .filter(|t| resolve_target(ctx, target_book, t) == *target_prop_id);
                target = Some(Node::str(written.unwrap_or_else(|| {
                    ctx.foreign
                        .column_name(target_book, *target_prop_id)
                        .unwrap_or_else(|| target_prop_id.to_string())
                })));
                aggregate = Some(Node::str(aggregate_name(a)));
            }
            let in_leaf = match p.in_leaf {
                ShownInLeaf::Always => Some("always"),
                ShownInLeaf::WhenFilled => None,
                ShownInLeaf::Never => Some("never"),
            };
            let book_ref = match &p.type_ {
                PropertyType::Relation { book_id } => Some(Node::str(book_id.to_string())),
                _ => None,
            };
            merge_owned(
                &mut entry,
                vec![
                    (
                        "id",
                        str_if(
                            p.id != provisional_column_id(book.id, &p.name),
                            p.id.to_string(),
                        )
                        .into(),
                    ),
                    ("name", Owned::Set(Node::str(&p.name))),
                    ("type", Owned::Set(Node::str(type_name(&p.type_)))),
                    ("options", options.into()),
                    ("option_colors", option_colors.into()),
                    ("book", book_ref.into()),
                    ("relation", relation.into()),
                    ("target", target.into()),
                    ("aggregate", aggregate.into()),
                    ("in_leaf", in_leaf.map(Node::str).into()),
                    ("formula", formulas.names.get(&p.id).map(Node::str).into()),
                ],
            );
            Node::Map(entry)
        })
        .collect()
}

/// `and: [file.folder == "<folder>", file.ext == "md", …]`: the rows are the
/// notes directly in the folder (§ 9.1). Other items are kept.
fn write_folder_filter(folder: &str, existing: Option<&Node>) -> Node {
    let folder_item = Node::str(expr::folder_filter(folder));
    let ext_item = Node::str(expr::EXT_FILTER);
    let and = |items: Vec<Node>| Node::Map(vec![("and".into(), Node::Seq(items))]);
    match existing {
        Some(Node::Map(entries)) if entries.len() == 1 && entries[0].0 == "and" => {
            let mut items = entries[0].1.as_seq().map(<[_]>::to_vec).unwrap_or_default();
            let folder_at = match items
                .iter()
                .position(|i| i.as_str().is_some_and(expr::is_folder_filter))
            {
                Some(at) => {
                    items[at] = folder_item;
                    at
                }
                None => {
                    items.insert(0, folder_item);
                    0
                }
            };
            if !items.contains(&ext_item) {
                items.insert(folder_at + 1, ext_item);
            }
            and(items)
        }
        None | Some(Node::Null) => and(vec![folder_item, ext_item]),
        Some(other) => and(vec![folder_item, ext_item, other.clone()]),
    }
}

fn write_formulas(
    book: &Book,
    existing: Option<&Node>,
    columns: &Columns,
    formulas: &Formulas,
) -> Option<Node> {
    let mut entries = existing
        .and_then(Node::as_map)
        .map(<[_]>::to_vec)
        .unwrap_or_default();
    entries.retain(|(name, _)| !formulas.is_stale(name));
    for property in &book.properties {
        let (
            Some(name),
            PropertyType::Rollup {
                relation_prop_id, ..
            },
        ) = (formulas.names.get(&property.id), &property.type_)
        else {
            continue;
        };
        let relation = columns.reference_name(*relation_prop_id);
        map_set(
            &mut entries,
            name,
            Node::str(expr::count_formula(&relation)),
        );
    }
    (!entries.is_empty() || existing.is_some()).then_some(Node::Map(entries))
}

fn write_properties(
    book: &Book,
    existing: Option<&Node>,
    columns: &Columns,
    formulas: &Formulas,
) -> Option<Node> {
    let mut entries = existing
        .and_then(Node::as_map)
        .map(<[_]>::to_vec)
        .unwrap_or_default();
    entries.retain(|(key, _)| {
        key.strip_prefix("formula.")
            .is_none_or(|name| !formulas.is_stale(name))
    });
    let mut set_display = |key: String, name: &str| {
        let mut entry = entries
            .iter()
            .find(|(k, _)| *k == key)
            .and_then(|(_, v)| v.as_map())
            .map(<[_]>::to_vec)
            .unwrap_or_default();
        map_set(&mut entry, "displayName", Node::str(name));
        map_set(&mut entries, &key, Node::Map(entry));
    };
    if let Some(title) = columns.title() {
        set_display("file.name".to_string(), &title.name);
    }
    for property in &book.properties {
        if let Some(formula) = formulas.names.get(&property.id) {
            set_display(format!("formula.{formula}"), &property.name);
        }
    }
    (!entries.is_empty() || existing.is_some()).then_some(Node::Map(entries))
}

fn write_views(
    book: &Book,
    existing: &[Node],
    columns: &Columns,
    old_columns: Option<&Columns>,
    formulas: &Formulas,
) -> Node {
    let existing_by_id: HashMap<Uuid, &Node> = view_ids(existing, book.id).into_iter().collect();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let views = book
        .views
        .iter()
        .map(|view| {
            let occurrence = seen.entry(view.name.as_str()).or_insert(0);
            let provisional = provisional_view_id(book.id, &view.name, *occurrence);
            *occurrence += 1;
            write_view(
                view,
                book,
                existing_by_id.get(&view.id).copied(),
                provisional,
                columns,
                old_columns,
                formulas,
            )
        })
        .collect();
    Node::Seq(views)
}

fn write_view(
    view: &View,
    book: &Book,
    existing: Option<&Node>,
    provisional_id: Uuid,
    columns: &Columns,
    old_columns: Option<&Columns>,
    formulas: &Formulas,
) -> Node {
    let mut entries = existing
        .and_then(Node::as_map)
        .map(<[_]>::to_vec)
        .unwrap_or_default();
    // Re-read with the new columns: a part that still reads the same keeps
    // its written form; one that names a renamed column does not.
    let reread = existing.map(|node| read_view_parts(node, book.id, columns));
    let unchanged =
        |same: fn(&ViewParts, &View) -> bool| reread.as_ref().is_some_and(|r| same(r, view));

    // A calendar read from `type: calendar` (O9-B) is rewritten as O9-A.
    let canonical_calendar = existing.is_some_and(|n| {
        n.get_str("type") == Some("table") && n.get_str("pinkha_view") == Some("calendar")
    });
    let type_kept = unchanged(|r, v| r.type_ == v.type_)
        && (!matches!(view.type_, ViewType::Calendar { .. }) || canonical_calendar);
    let (type_, group_by, calendar, calendar_date) = if type_kept {
        (Owned::Keep, Owned::Keep, Owned::Keep, Owned::Keep)
    } else {
        write_view_type(&view.type_, existing, columns)
    };
    let filters = if unchanged(|r, v| r.filters == v.filters) {
        Owned::Keep
    } else {
        // What Pinkha could not model is judged with the columns the file
        // was written with: a filter on a renamed column is Pinkha's.
        let kept = read_filters(
            existing.and_then(|n| n.get("filters")),
            old_columns.unwrap_or(columns),
        );
        write_view_filters(&view.filters, kept, columns)
    };
    let (sort, pinkha_sort) = if unchanged(|r, v| r.sorts == v.sorts) {
        (Owned::Keep, Owned::Keep)
    } else {
        // Native sort entries on what is not a column (`file.mtime`, a
        // formula) are Obsidian's: they stay, after Pinkha's.
        let judge = old_columns.unwrap_or(columns);
        let kept = existing
            .and_then(|n| n.get("sort"))
            .and_then(Node::as_seq)
            .unwrap_or(&[])
            .iter()
            .filter(|entry| {
                let property = entry
                    .get_str("column")
                    .filter(|c| !c.is_empty())
                    .or_else(|| entry.get_str("property"));
                property.is_none_or(|p| judge.target(p).is_none())
            })
            .cloned()
            .collect();
        write_sorts(&view.sorts, kept, columns)
    };
    let date_grouping = if unchanged(|r, v| r.date_grouping == v.date_grouping) {
        Owned::Keep
    } else {
        view.date_grouping
            .as_ref()
            .map(|g| write_date_grouping(g, columns))
            .into()
    };
    let order = write_order(
        book,
        existing.map(|n| n.get("order")),
        columns,
        old_columns,
        formulas,
    );
    merge_owned(
        &mut entries,
        vec![
            ("type", type_),
            ("name", Owned::Set(Node::str(&view.name))),
            ("filters", filters),
            ("groupBy", group_by),
            ("order", order),
            ("sort", sort),
            (
                "pinkha_id",
                str_if(view.id != provisional_id, view.id.to_string()).into(),
            ),
            ("pinkha_sort", pinkha_sort),
            ("pinkha_date_grouping", date_grouping),
            ("pinkha_view", calendar),
            ("pinkha_date", calendar_date),
        ],
    );
    Node::Map(entries)
}

/// `type`, `groupBy`, `pinkha_view`, `pinkha_date`.
fn write_view_type(
    type_: &ViewType,
    existing: Option<&Node>,
    columns: &Columns,
) -> (Owned, Owned, Owned, Owned) {
    let kind = |k: &str| Owned::Set(Node::str(k));
    match type_ {
        ViewType::List => (kind("list"), Owned::Remove, Owned::Remove, Owned::Remove),
        ViewType::Table => (kind("table"), Owned::Remove, Owned::Remove, Owned::Remove),
        ViewType::Gallery => (kind("cards"), Owned::Remove, Owned::Remove, Owned::Remove),
        ViewType::Kanban { group_by } => {
            let direction = existing
                .and_then(|n| n.get("groupBy"))
                .and_then(|g| g.get_str("direction"))
                .filter(|d| *d == "ASC" || *d == "DESC")
                .unwrap_or("ASC");
            let group = Node::Map(vec![
                (
                    "property".into(),
                    Node::str(columns.property_ref(*group_by)),
                ),
                ("direction".into(), Node::str(direction)),
            ]);
            (
                kind("kanban"),
                Owned::Set(group),
                Owned::Remove,
                Owned::Remove,
            )
        }
        // O9-A: Obsidian has no calendar; it shows a table.
        ViewType::Calendar { property_id } => (
            kind("table"),
            Owned::Remove,
            kind("calendar"),
            Owned::Set(Node::str(columns.reference_name(*property_id))),
        ),
    }
}

fn write_view_filters(filters: &[Filter], read: ReadFilters, columns: &Columns) -> Owned {
    let mut items: Vec<Node> = filters
        .iter()
        .filter_map(|f| {
            let target = columns.expr_target(f.property_id);
            let expression = match &f.condition {
                FilterCondition::Equal(value) => FilterExpr::Equal(target, value_literal(value)?),
                FilterCondition::Contains(needle) => FilterExpr::Contains(target, needle.clone()),
                FilterCondition::IsEmpty => FilterExpr::IsEmpty(target),
                FilterCondition::IsFilled => FilterExpr::IsFilled(target),
            };
            Some(Node::str(expr::write_filter(&expression)))
        })
        .collect();
    items.extend(read.kept);
    items.extend(read.other);
    if items.is_empty() {
        Owned::Remove
    } else {
        Owned::Set(Node::Map(vec![("and".into(), Node::Seq(items))]))
    }
}

/// O8-C: column sorts in Obsidian's native `sort:`; the whole list in
/// `pinkha_sort` only when a source is Pinkha's own (created, published,
/// manual then created) — the native list then carries the column sorts,
/// so Obsidian still sorts by what it can.
fn write_sorts(sorts: &[Sort], kept_native: Vec<Node>, columns: &Columns) -> (Owned, Owned) {
    let direction = |o: &Order| match o {
        Order::Ascending => "ASC",
        Order::Descending => "DESC",
    };
    let mut native: Vec<Node> = sorts
        .iter()
        .filter(|s| s.source == SortSource::Property)
        .map(|s| {
            Node::Map(vec![
                (
                    "property".into(),
                    Node::str(columns.property_ref(s.property_id)),
                ),
                ("direction".into(), Node::str(direction(&s.order))),
            ])
        })
        .collect();
    native.extend(kept_native);
    let native = if native.is_empty() {
        Owned::Remove
    } else {
        Owned::Set(Node::Seq(native))
    };
    if sorts.iter().all(|s| s.source == SortSource::Property) {
        return (native, Owned::Remove);
    }
    let pinkha = sorts
        .iter()
        .map(|s| {
            let source = match s.source {
                SortSource::Property => "property",
                SortSource::Created => "created",
                SortSource::Published => "published",
                SortSource::ManualThenCreated => "manual_then_created",
            };
            let mut entry = Vec::new();
            if matches!(
                s.source,
                SortSource::Property | SortSource::ManualThenCreated
            ) {
                entry.push((
                    "property".into(),
                    Node::str(columns.reference_name(s.property_id)),
                ));
            }
            entry.push(("source".into(), Node::str(source)));
            let order = match s.order {
                Order::Ascending => "ascending",
                Order::Descending => "descending",
            };
            entry.push(("order".into(), Node::str(order)));
            Node::Map(entry)
        })
        .collect();
    (native, Owned::Set(Node::Seq(pinkha)))
}

fn write_date_grouping(grouping: &DateGrouping, columns: &Columns) -> Node {
    let source = match &grouping.source {
        DateGroupingSource::Created => "created".to_string(),
        DateGroupingSource::Published => "published".to_string(),
        DateGroupingSource::Property(id) => columns.reference_name(*id),
    };
    let granularity = match grouping.granularity {
        DateGranularity::Year => "year",
        DateGranularity::Month => "month",
        DateGranularity::YearMonth => "year_month",
        DateGranularity::Day => "day",
    };
    Node::Map(vec![
        ("source".into(), Node::str(source)),
        ("granularity".into(), Node::str(granularity)),
        ("ascending".into(), Node::Bool(grouping.ascending)),
    ])
}

/// A column's entry in a view's `order`, if Obsidian can show it.
fn order_ref(property: &Property, formulas: &Formulas) -> Option<String> {
    match &property.type_ {
        PropertyType::Title => Some("file.name".to_string()),
        PropertyType::Rollup { .. } => formulas
            .names
            .get(&property.id)
            .map(|f| format!("formula.{f}")),
        _ => Some(obsidian::note_property_id(&property.name)),
    }
}

/// A view's columns. A new view shows every column; an existing view keeps
/// its own selection and order, follows renames, drops deleted columns and
/// gains the columns created since it was read.
///
/// `existing`: `None` for a new view, `Some(None)` for a view without `order`.
fn write_order(
    book: &Book,
    existing: Option<Option<&Node>>,
    columns: &Columns,
    old_columns: Option<&Columns>,
    formulas: &Formulas,
) -> Owned {
    let all = || {
        book.properties
            .iter()
            .filter_map(|p| order_ref(p, formulas))
            .map(Node::str)
            .collect::<Vec<_>>()
    };
    let items = match existing {
        None => return Owned::Set(Node::Seq(all())),
        Some(None) => return Owned::Keep,
        Some(Some(Node::Seq(items))) => items,
        Some(Some(_)) => return Owned::Keep,
    };
    let mut out: Vec<Node> = Vec::new();
    let mut shown: HashSet<Uuid> = HashSet::new();
    for item in items {
        let Some(text) = item.scalar_text() else {
            out.push(item.clone());
            continue;
        };
        let column = match obsidian::parse_property_id(&text) {
            PropertyId::Note(name) => old_columns.and_then(|c| c.find(&name)),
            PropertyId::Formula(name) => formulas.previously_owned.get(&name).copied(),
            PropertyId::File(name) if name == "name" => {
                old_columns.and_then(|c| c.title()).map(|p| p.id)
            }
            PropertyId::File(_) => None,
        };
        match column {
            Some(id) => {
                if let Some(entry) = columns.by_id(id).and_then(|p| order_ref(p, formulas)) {
                    shown.insert(id);
                    out.push(Node::str(entry));
                } else if matches!(obsidian::parse_property_id(&text), PropertyId::File(_)) {
                    out.push(item.clone());
                }
            }
            None => out.push(item.clone()),
        }
    }
    for property in &book.properties {
        let is_new = old_columns.is_none_or(|c| c.by_id(property.id).is_none());
        if !is_new || shown.contains(&property.id) {
            continue;
        }
        if let Some(entry) = order_ref(property, formulas) {
            let node = Node::str(entry);
            if !out.contains(&node) {
                out.push(node);
            }
        }
    }
    Owned::Set(Node::Seq(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> Vec<InlineText> {
        plain_runs(text)
    }

    fn sample_book() -> Book {
        let title = Property::new("Titre", PropertyType::Title);
        let status = Property::new("Statut", PropertyType::Selection(vec!["Lu".into()]));
        let mut book = Book::new(run("Lectures"), vec![title, status]);
        book.views[0].name = "Tous".into();
        book
    }

    #[test]
    fn a_new_book_gets_every_column_in_its_views() {
        let book = sample_book();
        let ctx = BaseContext::new("Lectures");
        let text = write_base(&book, &ctx, None);
        assert!(text.starts_with(&format!("pinkha:\n  id: {}\n  schema:\n", book.id)));
        assert!(text.contains("views:\n  - type: list\n    name: Tous\n    order:\n      - file.name\n      - Statut\n"));
        let parsed = parse_base(&text, &ctx).unwrap();
        assert_eq!(parsed.book, book);
    }

    #[test]
    fn a_non_pinkha_base_is_refused() {
        let ctx = BaseContext::new("X");
        assert_eq!(
            parse_base("views: []\n", &ctx).err(),
            Some(VaultFormatError::NotPinkhaBase)
        );
        assert_eq!(
            parse_base("pinkha: 3\n", &ctx).err(),
            Some(VaultFormatError::NotPinkhaBase)
        );
        assert!(matches!(
            parse_base("a: [", &ctx),
            Err(VaultFormatError::InvalidYaml(_))
        ));
    }

    #[test]
    fn malformed_pinkha_data_is_an_error() {
        let ctx = BaseContext::new("X");
        for text in [
            "pinkha:\n  id: nope\n",
            "pinkha:\n  schema: 3\n",
            "pinkha:\n  schema:\n    - type: text\n",
            "pinkha:\n  schema:\n    - name: A\n      type: blob\n",
            "pinkha:\n  schema:\n    - name: A\n      type: relation\n",
            "pinkha:\n  schema:\n    - name: A\n      type: rollup\n      aggregate: median\n",
            "pinkha:\n  schema:\n    - name: A\n      id: 12\n      type: text\n",
            "pinkha: {}\nviews: 3\n",
            "pinkha: {}\nviews:\n  - type: table\n",
        ] {
            assert!(
                matches!(
                    parse_base(text, &ctx),
                    Err(VaultFormatError::InvalidValue { .. })
                ),
                "{text}"
            );
        }
    }

    #[test]
    fn a_hand_written_base_gets_provisional_ids() {
        let ctx = BaseContext::new("Notes/Lectures");
        let text = "pinkha:\n  schema:\n    - name: Statut\n      type: text\nviews:\n  - type: table\n    name: A\n  - type: table\n    name: A\n";
        let parsed = parse_base(text, &ctx).unwrap();
        let book = &parsed.book;
        assert_eq!(book.id, provisional_book_id("Notes/Lectures"));
        assert_eq!(book.title, run("Lectures"));
        assert_eq!(
            book.properties[0].id,
            provisional_column_id(book.id, "Statut")
        );
        assert_ne!(book.views[0].id, book.views[1].id);
        // Nothing changes, so nothing gets an id written.
        let written = write_base(book, &ctx, Some(&parsed.extras));
        assert!(!written.contains("id:"), "{written}");
    }

    #[test]
    fn merge_owned_places_new_keys_next_to_their_neighbours() {
        let mut entries = vec![
            ("x".to_string(), Node::Int(1)),
            ("c".to_string(), Node::Int(3)),
        ];
        merge_owned(
            &mut entries,
            vec![
                ("a", Owned::Set(Node::Int(0))),
                ("b", Owned::Set(Node::Int(2))),
                ("c", Owned::Keep),
                ("d", Owned::Remove),
            ],
        );
        let keys: Vec<&str> = entries.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["x", "a", "b", "c"]);
        merge_owned(
            &mut entries,
            vec![("z", Owned::Set(Node::Null)), ("a", Owned::Keep)],
        );
        let keys: Vec<&str> = entries.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["x", "z", "a", "b", "c"]);
    }

    #[test]
    fn formula_slugs() {
        assert_eq!(formula_slug("Nombre d'auteurs"), "nombre_d_auteurs");
        assert_eq!(formula_slug("  ?? "), "rollup");
        assert_eq!(formula_slug("Été 2026"), "été_2026");
    }

    #[test]
    fn folder_filter_keeps_other_items() {
        let existing =
            yaml::load("and:\n  - file.hasTag(\"x\")\n  - file.folder == \"Old\"\n").unwrap();
        let node = write_folder_filter("New", Some(&existing));
        assert_eq!(
            yaml::emit(&Node::Map(vec![("f".into(), node)])),
            "f:\n  and:\n    - file.hasTag(\"x\")\n    - file.folder == \"New\"\n    - file.ext == \"md\"\n"
        );
        let other = yaml::load("or:\n  - a\n").unwrap();
        let node = write_folder_filter("New", Some(&other));
        assert_eq!(
            node.get("and").and_then(Node::as_seq).map(<[Node]>::len),
            Some(3)
        );
        let no_folder = yaml::load("and:\n  - x\n").unwrap();
        let node = write_folder_filter("N", Some(&no_folder));
        assert_eq!(
            node.get("and").and_then(Node::as_seq).map(|s| s[0].clone()),
            Some(Node::str("file.folder == \"N\""))
        );
    }

    #[test]
    fn foreign_columns_from_books() {
        let book = sample_book();
        let books = vec![book.clone()];
        let foreign: &dyn ForeignColumns = &books;
        assert_eq!(
            foreign
                .column_name(book.id, book.properties[1].id)
                .as_deref(),
            Some("Statut")
        );
        assert_eq!(
            foreign.column_id(book.id, "statut"),
            Some(book.properties[1].id)
        );
        assert_eq!(foreign.column_id(Uuid::nil(), "Statut"), None);
        assert_eq!(NoForeignColumns.column_name(book.id, book.id), None);
        assert_eq!(NoForeignColumns.column_id(book.id, "x"), None);
    }

    #[test]
    fn renamed_from_round_trip() {
        let book = sample_book();
        let ctx = BaseContext::new("Lectures");
        let mut extras = BaseExtras::default();
        extras.set_renamed_from(book.properties[1].id, "État");
        extras.set_renamed_from(book.properties[1].id, "Ignored");
        let text = write_base(&book, &ctx, Some(&extras));
        assert!(text.contains("renamed_from: État"), "{text}");
        let mut parsed = parse_base(&text, &ctx).unwrap();
        assert_eq!(
            parsed.extras.pending_renames(),
            vec![(book.properties[1].id, "État".to_string())]
        );
        parsed.extras.clear_renamed_from(book.properties[1].id);
        assert!(parsed.extras.pending_renames().is_empty());
        assert!(BaseExtras::default().pending_renames().is_empty());
        let mut not_a_map = BaseExtras { tree: Node::Int(1) };
        not_a_map.set_renamed_from(book.id, "x");
        not_a_map.clear_renamed_from(book.id);
        assert_eq!(not_a_map.tree, Node::Int(1));
    }
}
