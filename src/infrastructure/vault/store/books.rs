//! Books: a folder, its `.base`, and one leaf per row (§ 9).

use std::collections::HashMap;

use uuid::Uuid;

use super::index::{BookRecord, EntryAlias, Index, LeafRecord, Place};
use super::paths::{self, BASE_EXTENSION, out_of_compost};
use super::write::RowWrite;
use super::{MarkdownVaultStore, Vault, format_error, now, plain};
use crate::application::book_repository::BookRepository;
use crate::application::error::PinkhaError;
use crate::domain::book::{
    Book, BookLink, BookMeta, Entry, PropertyType, PropertyValue, latest_publication,
};
use crate::domain::leaf::{InlineText, Leaf};
use crate::infrastructure::vault::book_format::{
    BaseContext, BaseExtras, FrontmatterLookup, parse_base, plan_column_rename, read_row,
    should_write, validate_column_name, values_equivalent, write_base,
};
use crate::infrastructure::vault::dates::same_date;
use crate::infrastructure::vault::file_name::file_stem_for_title;
use crate::infrastructure::vault::leaf_format::LeafInline;
use crate::infrastructure::vault::yaml::{self, Node, map_remove, map_set};

fn keyed(type_: &PropertyType) -> bool {
    !matches!(type_, PropertyType::Title | PropertyType::Rollup { .. })
}

/// A publish date that only follows the creation date says nothing (N6).
fn own_publish_date<'a>(published: &'a str, created: &str) -> &'a str {
    if published.is_empty() || same_date(published, created) {
        ""
    } else {
        published
    }
}

/// Sets or clears `pinkha.deleted` in a `.base` (§ 20), and sets
/// `pinkha.title` when given: a book moved into a folder whose name is not
/// its title (a suffix the compost gave it) keeps its title there.
fn mark_deleted(
    text: &str,
    deleted: Option<&str>,
    title: Option<&str>,
) -> Result<String, PinkhaError> {
    let mut tree = yaml::load(text).map_err(|e| format_error(".base", e))?;
    if let Node::Map(root) = &mut tree
        && let Some((_, Node::Map(pinkha))) = root.iter_mut().find(|(k, _)| k == "pinkha")
    {
        match deleted {
            Some(at) => map_set(pinkha, "deleted", Node::str(at)),
            None => map_remove(pinkha, "deleted"),
        }
        if let Some(title) = title {
            map_set(pinkha, "title", Node::str(title));
        }
    }
    Ok(yaml::emit(
        &crate::infrastructure::vault::book_format::obsidian::normalise(&tree),
    ))
}

fn book_metas(
    index: &Index,
    mut records: Vec<BookRecord>,
    by_deletion: bool,
) -> Result<Vec<BookMeta>, PinkhaError> {
    if by_deletion {
        records.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
    }
    records.iter().map(|r| book_meta(index, r)).collect()
}

/// A record's metadata, its publication date read from its rows: the
/// rows in the same place as the book (a discarded row of a live book
/// sits in the compost, and publishes nothing).
fn book_meta(index: &Index, record: &BookRecord) -> Result<BookMeta, PinkhaError> {
    let dates = index.row_dates(record.id, record.place)?;
    let mut meta = record.meta();
    meta.published_at = latest_publication(
        &record.created_at,
        dates.iter().map(|(p, c)| (p.as_str(), c.as_str())),
    );
    Ok(meta)
}

impl Vault<'_> {
    fn live_book(&self, id: Uuid) -> Result<BookRecord, PinkhaError> {
        self.index
            .book(id)?
            .filter(|b| b.place == Place::Live)
            .ok_or(PinkhaError::NotFound(id))
    }

    /// The other live books, for rollup targets (§ 9.4 bis).
    fn foreign_books(&self, except: Uuid) -> Result<Vec<Book>, PinkhaError> {
        let mut out = Vec::new();
        for record in self.index.books(Place::Live)? {
            if record.id != except
                && let Some(book) = self.book_schema(record.id)?
            {
                out.push(book);
            }
        }
        Ok(out)
    }

    pub(crate) fn load_book(&self, id: Uuid) -> Result<Book, PinkhaError> {
        let record = self.live_book(id)?;
        self.forget_schema(id);
        let mut book = self.book_schema(id)?.ok_or(PinkhaError::NotFound(id))?;
        if book.created_at.is_none() {
            book.created_at = Some(record.created_at.clone());
        }
        book.entries = self.entries_of(&book)?;
        Ok(book)
    }

    /// The rows of a book, as entries: in the app's order while the index
    /// remembers it, then by creation.
    pub(super) fn entries_of(&self, book: &Book) -> Result<Vec<Entry>, PinkhaError> {
        let rows = self.index.rows_of(book.id)?;
        let aliases = self.index.entry_aliases(book.id)?;
        Ok(Self::entries_from(book, rows, &aliases))
    }

    /// Entries from a book's row records, in the order of `aliases` first.
    pub(super) fn entries_from(
        book: &Book,
        mut rows: Vec<LeafRecord>,
        aliases: &[EntryAlias],
    ) -> Vec<Entry> {
        let position = |row: &LeafRecord| aliases.iter().position(|a| a.leaf_id == row.id);
        rows.sort_by(|a, b| match (position(a), position(b)) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a
                .created_at
                .cmp(&b.created_at)
                .then_with(|| a.path.cmp(&b.path)),
        });
        let title_column = book
            .properties
            .iter()
            .find(|p| p.type_ == PropertyType::Title)
            .map(|p| p.id);
        rows.into_iter()
            .map(|row| {
                let alias = aliases.iter().find(|a| a.leaf_id == row.id);
                let mut values = row.row_values.clone();
                if let Some(column) = title_column
                    && !row.title.is_empty()
                {
                    values.insert(column, PropertyValue::Title(row.title.clone()));
                }
                Entry {
                    id: alias.map_or(row.id, |a| a.entry_id),
                    created_at: row.created_at.clone(),
                    published_at: if row.published_at.is_empty() {
                        row.created_at.clone()
                    } else {
                        row.published_at.clone()
                    },
                    values,
                    leaf_id: if alias.is_some_and(|a| a.tabular) {
                        None
                    } else {
                        Some(row.id)
                    },
                    deleted_at: row.deleted_at.clone(),
                }
            })
            .collect()
    }

    pub(crate) fn save_book(&self, book: &Book) -> Result<(), PinkhaError> {
        self.save_book_with(book, true)
    }

    /// Saves a book's folder and `.base`; its rows too when `with_rows`.
    /// Without, the rows already in the folder are left as they are (the
    /// migration writes the schema before any row exists).
    pub(super) fn save_book_with(&self, book: &Book, with_rows: bool) -> Result<(), PinkhaError> {
        for property in book.properties.iter().filter(|p| keyed(&p.type_)) {
            validate_column_name(book, &property.name, Some(property.id))
                .map_err(|e| PinkhaError::InvalidOperation(e.to_string()))?;
        }
        let mut record = self.index.book(book.id)?;
        if record.as_ref().is_some_and(|r| r.place == Place::Compost) {
            self.restore_book(book.id)?;
            record = self.index.book(book.id)?;
        }
        let mut book = book.clone();
        if book.created_at.as_deref().is_none_or(str::is_empty) {
            book.created_at = Some(record.as_ref().map_or_else(now, |r| r.created_at.clone()));
        }
        let wanted = file_stem_for_title(&plain(&book.title));
        let (folder, base_path) = match &record {
            None => {
                let folder = self.unique_dir_path("", &wanted, None)?;
                self.fs.create_dir_all(&folder)?;
                let base = paths::join(
                    &folder,
                    &format!("{}{BASE_EXTENSION}", paths::file_name(&folder)),
                );
                (folder, base)
            }
            Some(r) if Self::stem_suits(paths::file_name(&r.path), &wanted) => {
                (r.path.clone(), r.base_path.clone())
            }
            Some(r) => self.rename_book_folder(r, &wanted)?,
        };

        let links = self.quiet_links();
        let inline = LeafInline { links: &links };
        let foreign = if book
            .properties
            .iter()
            .any(|p| matches!(p.type_, PropertyType::Rollup { .. }))
        {
            self.foreign_books(book.id)?
        } else {
            vec![]
        };
        let ctx = BaseContext::new(&folder)
            .with_inline(&inline)
            .with_foreign(&foreign);
        let existing = self.fs.read(&base_path).ok();
        if let Some(text) = &existing {
            self.rename_columns(&book, text, &ctx)?;
        }
        let existing = self.fs.read(&base_path).ok();
        if let Some(text) = should_write(existing.as_deref(), &book, &ctx)
            .map_err(|e| format_error(&base_path, e))?
        {
            self.fs.write_atomic(&base_path, &text)?;
        }
        self.forget_schema(book.id);
        self.index.put_book(&BookRecord {
            id: book.id,
            path: folder.clone(),
            base_path,
            place: Place::Live,
            title: book.title.clone(),
            cover: book.cover.clone(),
            icon: book.icon.clone(),
            created_at: book.created_at.clone().unwrap_or_else(now),
            updated_at: now(),
            deleted_at: None,
            notion_id: book.notion_id.clone(),
            claimed_id: None,
            manual_order: book.manual_order,
            next_book_id: book.next_book_id,
        })?;
        if with_rows {
            self.save_rows(&book, &folder)
        } else {
            Ok(())
        }
    }

    /// Renames a book's folder and its `.base` after a title change, and
    /// the links to the book and to its rows (§ 9.7, last paragraph).
    fn rename_book_folder(
        &self,
        record: &BookRecord,
        wanted: &str,
    ) -> Result<(String, String), PinkhaError> {
        let folder =
            self.unique_dir_path(paths::parent(&record.path), wanted, Some(&record.path))?;
        let mut affected = vec![record.id];
        affected.extend(self.index.leaves_under(&record.path)?.iter().map(|r| r.id));
        let base = paths::join(
            &folder,
            &format!("{}{BASE_EXTENSION}", paths::file_name(&folder)),
        );
        self.with_backlinks(&affected, &[], || {
            self.move_path(&record.path, &folder)?;
            let moved_base = paths::rebase(&record.base_path, &record.path, &folder);
            self.move_path(&moved_base, &base)?;
            self.forget_under(&record.path)?;
            let mut moved = record.clone();
            moved.path = folder.clone();
            moved.base_path = base.clone();
            self.index.put_book(&moved)?;
            self.forget_schema(record.id);
            self.index_folder(&folder)
        })?;
        Ok((folder, base))
    }

    /// The rename protocol of § 9.7: the `.base` first, marked with
    /// `renamed_from`; then every row; then the mark cleared.
    fn rename_columns(
        &self,
        book: &Book,
        base_text: &str,
        ctx: &BaseContext<'_>,
    ) -> Result<(), PinkhaError> {
        let old = parse_base(base_text, ctx)
            .map_err(|e| format_error(".base", e))?
            .book;
        let renamed: Vec<(Uuid, String)> = book
            .properties
            .iter()
            .filter(|p| {
                old.properties
                    .iter()
                    .any(|o| o.id == p.id && o.name != p.name && keyed(&o.type_))
            })
            .map(|p| (p.id, p.name.clone()))
            .collect();
        if renamed.is_empty() {
            return Ok(());
        }
        let mut frontmatters = Vec::new();
        for row in self.index.rows_of(book.id)? {
            if row.place == Place::Live {
                frontmatters.push((row.id, self.parse_record(&row)?.frontmatter));
            }
        }
        let rows: Vec<(Uuid, &dyn FrontmatterLookup)> = frontmatters
            .iter()
            .map(|(id, fm)| (*id, fm as &dyn FrontmatterLookup))
            .collect();
        let mut current = old;
        let mut extras = BaseExtras::from_text(base_text).map_err(|e| format_error(".base", e))?;
        let mut rows_to_edit = false;
        for (column, name) in renamed {
            let plan = plan_column_rename(&current, Some(&extras), column, &name, &rows)
                .map_err(|e| PinkhaError::InvalidOperation(e.to_string()))?;
            rows_to_edit |= !plan.rows.is_empty();
            current = plan.book;
            extras = plan.extras;
        }
        if !rows_to_edit {
            return Ok(());
        }
        let record = self.live_book(book.id)?;
        let text = write_base(book, ctx, Some(&extras));
        self.fs.write_atomic(&record.base_path, &text)?;
        self.forget_schema(book.id);
        let extras = BaseExtras::from_text(&text).map_err(|e| format_error(".base", e))?;
        self.finish_renames(book.id, extras)
    }

    /// Writes the rows of a saved book: one leaf per entry, in the book's
    /// folder (§ 9.1). Only rows whose values, title or date changed are
    /// written.
    fn save_rows(&self, book: &Book, folder: &str) -> Result<(), PinkhaError> {
        let title_column = book
            .properties
            .iter()
            .find(|p| p.type_ == PropertyType::Title)
            .map(|p| p.id);
        let existing = self.index.rows_of(book.id)?;
        let mut aliases = Vec::new();
        for entry in &book.entries {
            let leaf_id = entry.leaf_id.unwrap_or(entry.id);
            aliases.push(EntryAlias {
                entry_id: entry.id,
                leaf_id,
                tabular: entry.leaf_id.is_none(),
            });
            let title: Option<Vec<InlineText>> = title_column
                .and_then(|c| entry.values.get(&c))
                .and_then(|v| match v {
                    PropertyValue::Title(runs) if !runs.is_empty() => Some(runs.clone()),
                    _ => None,
                });
            let row = RowWrite {
                book,
                values: &entry.values,
                stale_keys: vec![],
            };
            let deleted = entry.deleted_at.is_some();
            match self.index.leaf(leaf_id)? {
                None => {
                    let mut leaf = Leaf::new(title.unwrap_or_default());
                    leaf.id = leaf_id;
                    leaf.created_at = Some(entry.created_at.clone()).filter(|c| !c.is_empty());
                    leaf.published_at =
                        own_publish_date(&entry.published_at, &entry.created_at).to_string();
                    self.save_leaf(&leaf, Some(row), Some(folder))?;
                    if deleted {
                        self.compost_leaf(leaf_id, entry.deleted_at.clone())?;
                    }
                }
                Some(record) if record.place == Place::Compost => {
                    if !deleted {
                        self.restore_leaf(leaf_id, Some(folder))?;
                        self.write_row(leaf_id, title, entry, row, folder)?;
                    }
                }
                Some(record) => {
                    let in_book = record.book_id == Some(book.id);
                    if !in_book && deleted {
                        continue;
                    }
                    if !in_book || self.row_changed(&record, entry, title.as_deref(), book) {
                        self.write_row(leaf_id, title, entry, row, folder)?;
                    }
                    if deleted {
                        self.compost_leaf(leaf_id, entry.deleted_at.clone())?;
                    }
                }
            }
        }
        for row in existing {
            if aliases.iter().any(|a| a.leaf_id == row.id) {
                continue;
            }
            match row.place {
                // A purged entry: its leaf was in the compost, and goes.
                Place::Compost => self.purge_leaf(row.id)?,
                // A row the book no longer lists is never deleted: it
                // becomes a loose leaf at the root.
                Place::Live => {
                    let leaf = self.load_leaf(row.id)?;
                    self.save_leaf(&leaf, None, Some(""))?;
                }
            }
        }
        self.index.set_entry_aliases(book.id, &aliases)
    }

    fn write_row(
        &self,
        leaf_id: Uuid,
        title: Option<Vec<InlineText>>,
        entry: &Entry,
        row: RowWrite<'_>,
        folder: &str,
    ) -> Result<(), PinkhaError> {
        let mut leaf = self.load_leaf(leaf_id)?;
        if let Some(title) = title {
            leaf.title = title;
        }
        let created = leaf.created_at.clone().unwrap_or_default();
        leaf.published_at = own_publish_date(&entry.published_at, &created).to_string();
        self.save_leaf(&leaf, Some(row), Some(folder))?;
        Ok(())
    }

    fn row_changed(
        &self,
        record: &LeafRecord,
        entry: &Entry,
        title: Option<&[InlineText]>,
        book: &Book,
    ) -> bool {
        let empty = PropertyValue::Empty;
        let values = book.properties.iter().filter(|p| keyed(&p.type_)).any(|p| {
            !values_equivalent(
                record.row_values.get(&p.id).unwrap_or(&empty),
                entry.values.get(&p.id).unwrap_or(&empty),
            )
        });
        let retitled = title.is_some_and(|t| t != record.title.as_slice());
        let published = own_publish_date(&entry.published_at, &record.created_at)
            != own_publish_date(&record.published_at, &record.created_at);
        values || retitled || published
    }

    /// Discards a book: its folder, rows included, to the compost, on
    /// `deleted_at` (now when `None`).
    pub(super) fn compost_book(
        &self,
        id: Uuid,
        deleted_at: Option<String>,
    ) -> Result<(), PinkhaError> {
        let record = self.live_book(id)?;
        let target = self.compost_dir_for(&record.path)?;
        self.move_path(&record.path, &target)?;
        self.forget_under(&record.path)?;
        self.forget_schema(id);
        let base_path = paths::rebase(&record.base_path, &record.path, &target);
        let deleted_at = deleted_at.unwrap_or_else(now);
        let text = self.fs.read(&base_path)?;
        let title = self.title_if_renamed(&record, &target);
        self.fs.write_atomic(
            &base_path,
            &mark_deleted(&text, Some(&deleted_at), title.as_deref())?,
        )?;
        self.index.put_book(&BookRecord {
            path: target,
            base_path,
            place: Place::Compost,
            deleted_at: Some(deleted_at),
            ..record
        })
    }

    /// The book's title as Markdown, when moving it to `to` changes the
    /// name of its folder (which carries the title when no key does).
    fn title_if_renamed(&self, record: &BookRecord, to: &str) -> Option<String> {
        if paths::file_name(&record.path) == paths::file_name(to) {
            return None;
        }
        let links = self.quiet_links();
        let inline = LeafInline { links: &links };
        Some(
            crate::infrastructure::vault::book_format::InlineMarkdown::markdown_of(
                &inline,
                &record.title,
            ),
        )
    }

    pub(crate) fn restore_book(&self, id: Uuid) -> Result<(), PinkhaError> {
        let record = self
            .index
            .book(id)?
            .filter(|b| b.place == Place::Compost)
            .ok_or(PinkhaError::NotFound(id))?;
        let origin = self.nearest_live_container(out_of_compost(paths::parent(&record.path)))?;
        let wanted = file_stem_for_title(&plain(&record.title));
        let folder = self.unique_dir_path(&origin, &wanted, None)?;
        self.move_path(&record.path, &folder)?;
        self.prune_empty_compost_dirs(paths::parent(&record.path))?;
        let moved_base = paths::rebase(&record.base_path, &record.path, &folder);
        let base = paths::join(
            &folder,
            &format!("{}{BASE_EXTENSION}", paths::file_name(&folder)),
        );
        self.move_path(&moved_base, &base)?;
        let text = self.fs.read(&base)?;
        let title = self.title_if_renamed(&record, &folder);
        self.fs
            .write_atomic(&base, &mark_deleted(&text, None, title.as_deref())?)?;
        self.index.put_book(&BookRecord {
            path: folder.clone(),
            base_path: base,
            place: Place::Live,
            deleted_at: None,
            updated_at: now(),
            ..record
        })?;
        self.forget_schema(id);
        self.index_folder(&folder)
    }

    fn purge_book(&self, id: Uuid) -> Result<(), PinkhaError> {
        let Some(record) = self.index.book(id)?.filter(|b| b.place == Place::Compost) else {
            return Err(PinkhaError::InvalidOperation(format!(
                "book {id} must be soft-deleted before it can be purged"
            )));
        };
        self.send_to_trash(&record.path)?;
        self.index.remove_book(id)?;
        self.prune_empty_compost_dirs(paths::parent(&record.path))?;
        self.index.set_entry_aliases(id, &[])
    }

    /// Writes `pinkha.order` in each book's `.base` — only in those whose
    /// order changes (§ 17: a `.base` is written only when its meaning
    /// does; dragging one book does not rewrite every other).
    fn set_book_manual_order(&self, ordered_ids: &[Uuid]) -> Result<(), PinkhaError> {
        for (index, id) in ordered_ids.iter().enumerate() {
            let Ok(mut record) = self.live_book(*id) else {
                continue;
            };
            let order = i32::try_from(index).ok();
            if record.manual_order == order {
                continue;
            }
            let node = order.map(|o| Node::Int(i64::from(o)));
            self.write_pinkha_key(&record, "order", node)?;
            record.manual_order = order;
            self.index.put_book(&record)?;
        }
        Ok(())
    }

    /// Sets one key under `pinkha:` in a book's `.base`, live or composted,
    /// and writes the file only if that changes it (§ 17).
    fn write_pinkha_key(
        &self,
        record: &BookRecord,
        key: &str,
        value: Option<Node>,
    ) -> Result<(), PinkhaError> {
        let text = self.fs.read(&record.base_path)?;
        if let Some(updated) = with_pinkha_key(&text, key, value)? {
            self.fs.write_atomic(&record.base_path, &updated)?;
        }
        self.forget_schema(record.id);
        Ok(())
    }

    /// Writes `pinkha.next_book` (§ 23). The next book's own file must state
    /// its id: a provisional one comes from its folder's name (§ 5.2), and
    /// renaming the folder would break the link.
    fn set_next_book(&self, id: Uuid, next: Option<Uuid>) -> Result<(), PinkhaError> {
        let record_of = |book| self.index.book(book)?.ok_or(PinkhaError::NotFound(book));
        let mut record = record_of(id)?;
        if record.next_book_id == next {
            return Ok(());
        }
        if let Some(next) = next {
            let mut target = record_of(next)?;
            self.write_pinkha_key(&target, "id", Some(Node::str(next.to_string())))?;
            if target.claimed_id.take().is_some() {
                self.index.put_book(&target)?;
            }
        }
        let node = next.map(|n| Node::str(n.to_string()));
        self.write_pinkha_key(&record, "next_book", node)?;
        record.next_book_id = next;
        self.index.put_book(&record)
    }

    fn book_links(&self) -> Result<Vec<BookLink>, PinkhaError> {
        let mut links = Vec::new();
        for place in [Place::Live, Place::Compost] {
            links.extend(self.index.books(place)?.iter().map(|record| BookLink {
                book_id: record.id,
                next: record.next_book_id,
                live: place == Place::Live,
            }));
        }
        Ok(links)
    }
}

/// The `.base` text with `pinkha.<key>` set to `value` (removed for `None`),
/// or `None` when it already says so.
fn with_pinkha_key(
    text: &str,
    key: &str,
    value: Option<Node>,
) -> Result<Option<String>, PinkhaError> {
    let mut tree = yaml::load(text).map_err(|e| format_error(".base", e))?;
    let Node::Map(root) = &mut tree else {
        return Ok(None);
    };
    let Some((_, Node::Map(pinkha))) = root.iter_mut().find(|(k, _)| k == "pinkha") else {
        return Ok(None);
    };
    let current = pinkha
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone());
    if current == value {
        return Ok(None);
    }
    match value {
        Some(node) => map_set(pinkha, key, node),
        None => map_remove(pinkha, key),
    }
    Ok(Some(yaml::emit(
        &crate::infrastructure::vault::book_format::obsidian::normalise(&tree),
    )))
}

impl BookRepository for MarkdownVaultStore {
    fn find_by_notion_id(&self, notion_id: &str) -> Result<Option<Uuid>, PinkhaError> {
        self.read(|index| index.live_book_by_notion_id(notion_id))
    }

    fn save(&self, db: &Book) -> Result<(), PinkhaError> {
        self.with(|v| v.save_book(db))
    }

    fn save_together(&self, books: &[Book]) -> Result<(), PinkhaError> {
        self.with(|v| books.iter().try_for_each(|book| v.save_book(book)))
    }

    fn load(&self, id: Uuid) -> Result<Book, PinkhaError> {
        match self.peek(|v| v.load_book(id).map(Some)) {
            Some(book) => Ok(book),
            None => self.with(|v| v.load_book(id)),
        }
    }

    /// A leaf's file is in one folder, so in one book at most (§ 9.8).
    fn candidate_books_for_leaf(&self, leaf_id: Uuid) -> Result<Vec<BookMeta>, PinkhaError> {
        self.read(|index| {
            let book = match index.leaf(leaf_id)?.and_then(|leaf| leaf.book_id) {
                Some(id) => index.book(id)?.filter(|b| b.place == Place::Live),
                None => None,
            };
            book_metas(index, book.into_iter().collect(), false)
        })
    }

    fn list_meta(&self) -> Result<Vec<BookMeta>, PinkhaError> {
        self.read(|index| book_metas(index, index.books(Place::Live)?, false))
    }

    fn cells_kept_by_leaf(
        &self,
        book: &Book,
        leaf_id: Uuid,
    ) -> Result<HashMap<Uuid, PropertyValue>, PinkhaError> {
        self.with(|v| {
            let Some(record) = v.index.leaf(leaf_id)?.filter(|r| r.place == Place::Live) else {
                return Ok(HashMap::new());
            };
            let frontmatter = v.parse_record(&record)?.frontmatter;
            let links = v.links(Some(leaf_id));
            Ok(read_row(book, &frontmatter, &[], &links, v.zone).values)
        })
    }

    fn delete(&self, id: Uuid) -> Result<(), PinkhaError> {
        self.with(|v| v.compost_book(id, None))
    }

    fn list_deleted(&self) -> Result<Vec<BookMeta>, PinkhaError> {
        self.read(|index| book_metas(index, index.books(Place::Compost)?, true))
    }

    fn restore(&self, id: Uuid) -> Result<(), PinkhaError> {
        self.with(|v| v.restore_book(id))
    }

    fn purge(&self, id: Uuid) -> Result<(), PinkhaError> {
        self.with(|v| v.purge_book(id))
    }

    fn set_manual_order(&self, ordered_ids: &[Uuid]) -> Result<(), PinkhaError> {
        self.with(|v| v.set_book_manual_order(ordered_ids))
    }

    fn book_links(&self) -> Result<Vec<BookLink>, PinkhaError> {
        self.with(|v| v.book_links())
    }

    fn set_next_book(&self, id: Uuid, next: Option<Uuid>) -> Result<(), PinkhaError> {
        self.with(|v| v.set_next_book(id, next))
    }
}
