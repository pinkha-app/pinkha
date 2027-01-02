//! Writing one leaf file, moving files without ever overwriting one, and
//! rewriting the links that a move breaks (§§ 1.2, 3.3–3.5, 5.4).

use std::collections::HashMap;

use uuid::Uuid;

use super::index::{LeafRecord, Place};
use super::links::{CachedPassage, IndexLinks, passage_path};
use super::paths::{self, LEAF_EXTENSION};
use super::{
    Fingerprint, Vault, VaultCondition, all_tags, body_text, fingerprint, format_error,
    link_targets, now,
};
use crate::application::block_text::BlockText;
use crate::application::error::PinkhaError;
use crate::domain::book::{Book, PropertyType, PropertyValue};
use crate::domain::leaf::{Block, BlockContent, Leaf};
use crate::infrastructure::vault::book_format::{
    BaseContext, parse_base, read_row, row_frontmatter, row_keys,
};
use crate::infrastructure::vault::file_name::{UNTITLED, without_duplicate_suffix};
use crate::infrastructure::vault::leaf_format::{
    LeafInline, ParseContext, ParsedLeaf, RowFrontmatter, WriteContext, parse_leaf, write_leaf,
};

/// What a folder makes of the leaves directly in it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Ctx {
    pub shelf: Option<Uuid>,
    pub parent: Option<Uuid>,
    pub book: Option<Uuid>,
}

impl Ctx {
    pub fn of(record: &LeafRecord) -> Self {
        Self {
            shelf: record.shelf_id,
            parent: record.parent_leaf_id,
            book: record.book_id,
        }
    }
}

/// A row's column values to write with its leaf.
pub(crate) struct RowWrite<'b> {
    pub book: &'b Book,
    pub values: &'b HashMap<Uuid, PropertyValue>,
    /// Keys to remove: the old names of renamed columns (§ 9.7).
    pub stale_keys: Vec<String>,
}

pub(crate) struct LeafWrite<'b> {
    pub path: String,
    pub leaf: Leaf,
    pub previous: Option<ParsedLeaf>,
    pub place: Place,
    pub deleted_at: Option<String>,
    pub ctx: Ctx,
    pub row: Option<RowWrite<'b>>,
}

impl Vault<'_> {
    /// The index's links as one leaf sees them; the names that resolve to
    /// nothing are noted for [`Vault::index_links`].
    pub(crate) fn links(&self, current: Option<Uuid>) -> IndexLinks<'_> {
        IndexLinks {
            index: self.index,
            cache: self.cache,
            passages_dir: self.passages_dir,
            current,
            misses: Some(&self.misses),
        }
    }

    /// The index's links for what is not a leaf being indexed (a `.base`).
    pub(crate) fn quiet_links(&self) -> IndexLinks<'_> {
        IndexLinks {
            index: self.index,
            cache: self.cache,
            passages_dir: self.passages_dir,
            current: None,
            misses: None,
        }
    }

    /// Indexes what a leaf links to, and the names it could not resolve
    /// since its text was last parsed (`unresolved_links`, § 7.1).
    pub(crate) fn index_links(&self, id: Uuid, targets: &[Uuid]) -> Result<(), PinkhaError> {
        self.index.set_links(id, targets)?;
        let misses: Vec<String> = std::mem::take(&mut *self.misses.borrow_mut())
            .into_iter()
            .collect();
        self.index.set_unresolved(id, &misses)
    }

    /// Reads a leaf's text. `id_path` is the path its provisional id comes
    /// from; `id` overrides the id the file states (a duplicated id, § 5.1).
    pub(crate) fn parse_text(
        &self,
        text: &str,
        path: &str,
        id_path: &str,
        ctx: &Ctx,
        id: Option<Uuid>,
    ) -> Result<ParsedLeaf, PinkhaError> {
        let stem = paths::leaf_stem(paths::file_name(path)).unwrap_or(UNTITLED);
        self.misses.borrow_mut().clear();
        let links = self.links(id);
        let parse_ctx = ParseContext {
            file_stem: stem,
            relative_path: id_path,
            zone: self.zone,
            links: &links,
            shelf_id: ctx.shelf,
            parent_leaf_id: ctx.parent,
        };
        let mut parsed = parse_leaf(text, &parse_ctx).map_err(|e| format_error(path, e))?;
        if let Some(id) = id {
            parsed.leaf.id = id;
        }
        Ok(parsed)
    }

    /// Reads an indexed leaf as the app knows it: its blocks keep the ids
    /// they had at the last save, unless the file changed outside the app.
    pub(crate) fn parse_record(&self, record: &LeafRecord) -> Result<ParsedLeaf, PinkhaError> {
        self.parse_record_text(record, &self.fs.read(&record.path)?)
    }

    /// [`Vault::parse_record`], for a file already read.
    pub(crate) fn parse_record_text(
        &self,
        record: &LeafRecord,
        text: &str,
    ) -> Result<ParsedLeaf, PinkhaError> {
        let mut parsed = self.parse_text(
            text,
            &record.path,
            &record.id_path,
            &Ctx::of(record),
            Some(record.id),
        )?;
        parsed.remap_block_ids(&self.index.block_ids(record.id, &fingerprint(text))?);
        Ok(parsed)
    }

    /// The schema of a live book (no rows), from its `.base`.
    pub(crate) fn book_schema(&self, id: Uuid) -> Result<Option<Book>, PinkhaError> {
        if let Some(book) = self.schemas.borrow().get(&id) {
            return Ok(Some(book.clone()));
        }
        let Some(record) = self.index.book(id)? else {
            return Ok(None);
        };
        let text = self.fs.read(&record.base_path)?;
        let links = self.quiet_links();
        let inline = LeafInline { links: &links };
        // A rollup names its target column in the related book, by name:
        // without the other books, it would read back as a provisional id
        // and lose its target at the first reload.
        let foreign = if text.contains("rollup") {
            self.other_schemas(id)?
        } else {
            Vec::new()
        };
        let folder = match record.place {
            Place::Live => record.path.as_str(),
            Place::Compost => paths::out_of_compost(&record.path),
        };
        let ctx = BaseContext::new(folder)
            .with_inline(&inline)
            .with_foreign(&foreign);
        let book = parse_base(&text, &ctx)
            .map_err(|e| format_error(&record.base_path, e))?
            .book;
        self.schemas.borrow_mut().insert(id, book.clone());
        Ok(Some(book))
    }

    /// The other books' columns, read without their own rollups' targets:
    /// what a rollup's target name is resolved against.
    fn other_schemas(&self, except: Uuid) -> Result<Vec<Book>, PinkhaError> {
        let mut out = Vec::new();
        for place in [Place::Live, Place::Compost] {
            for record in self.index.books(place)? {
                if record.id == except {
                    continue;
                }
                let Ok(text) = self.fs.read(&record.base_path) else {
                    continue;
                };
                let ctx = BaseContext::new(&record.path);
                if let Ok(parsed) = parse_base(&text, &ctx) {
                    out.push(parsed.book);
                }
            }
        }
        Ok(out)
    }

    pub(crate) fn forget_schema(&self, id: Uuid) {
        self.schemas.borrow_mut().remove(&id);
    }

    /// What a live folder is: the root, a shelf, a book, or the sub-pages of a leaf.
    pub(crate) fn container_of(&self, dir: &str) -> Result<Ctx, PinkhaError> {
        if dir.is_empty() {
            return Ok(Ctx::default());
        }
        if let Some(shelf) = self.index.shelf_at(dir)?.filter(|s| s.place == Place::Live) {
            return Ok(Ctx {
                shelf: Some(shelf.id),
                ..Ctx::default()
            });
        }
        if let Some(book) = self.index.book_at(dir)?.filter(|b| b.place == Place::Live) {
            return Ok(Ctx {
                book: Some(book.id),
                ..Ctx::default()
            });
        }
        if let Some(leaf) = self
            .index
            .leaf_at(&format!("{dir}{LEAF_EXTENSION}"))?
            .filter(|l| l.place == Place::Live)
        {
            return Ok(Ctx {
                shelf: if leaf.book_id.is_some() {
                    None
                } else {
                    leaf.shelf_id
                },
                parent: Some(leaf.id),
                book: None,
            });
        }
        Ok(Ctx::default())
    }

    /// True for the root and for any live shelf, book or sub-page folder.
    pub(crate) fn is_live_container(&self, dir: &str) -> Result<bool, PinkhaError> {
        Ok(dir.is_empty() || self.container_of(dir)? != Ctx::default())
    }

    /// The nearest live folder at or above `dir`: where a restored item goes
    /// when its original folder is gone.
    pub(crate) fn nearest_live_container(&self, dir: &str) -> Result<String, PinkhaError> {
        let mut dir = dir.to_string();
        while !self.is_live_container(&dir)? {
            dir = paths::parent(&dir).to_string();
        }
        Ok(dir)
    }

    fn names_in(&self, dir: &str) -> Result<Vec<super::DirEntry>, PinkhaError> {
        match self.fs.kind(dir)? {
            Some(super::EntryKind::Dir) => Ok(self.fs.list(dir)?),
            _ => Ok(vec![]),
        }
    }

    /// A free path for a leaf named `stem` in `dir` (§ 3.3): `Note.md`, then
    /// `Note 2.md`… A name is taken by a file or by a folder of the same
    /// name, which would read as its sub-pages (§ 2.2). `own` is the leaf's
    /// current file, which never collides with itself.
    pub(crate) fn unique_leaf_path(
        &self,
        dir: &str,
        stem: &str,
        own: Option<&str>,
    ) -> Result<String, PinkhaError> {
        let entries = self.names_in(dir)?;
        let own_file = own.map(paths::file_name).map(paths::name_key);
        let own_dir = own
            .map(|p| paths::file_name(paths::subpage_dir(p)))
            .map(paths::name_key);
        for n in 1..=u32::MAX {
            let candidate = if n == 1 {
                stem.to_string()
            } else {
                format!("{stem} {n}")
            };
            let file_key = paths::name_key(&format!("{candidate}{LEAF_EXTENSION}"));
            let dir_key = paths::name_key(&candidate);
            let taken = entries.iter().any(|e| {
                let key = paths::name_key(&e.name);
                match e.kind {
                    super::EntryKind::File => key == file_key && own_file.as_ref() != Some(&key),
                    super::EntryKind::Dir => key == dir_key && own_dir.as_ref() != Some(&key),
                }
            });
            if !taken {
                return Ok(paths::join(dir, &format!("{candidate}{LEAF_EXTENSION}")));
            }
        }
        Err(PinkhaError::InvalidOperation(format!(
            "no free name for `{stem}` in `{dir}`"
        )))
    }

    /// A free folder for a shelf or a book named `stem` in `dir`. A leaf of
    /// the same name takes the name: the folder takes the suffix (§ 2.2).
    pub(crate) fn unique_dir_path(
        &self,
        dir: &str,
        stem: &str,
        own: Option<&str>,
    ) -> Result<String, PinkhaError> {
        let entries = self.names_in(dir)?;
        let own_key = own.map(paths::file_name).map(paths::name_key);
        for n in 1..=u32::MAX {
            let candidate = if n == 1 {
                stem.to_string()
            } else {
                format!("{stem} {n}")
            };
            let dir_key = paths::name_key(&candidate);
            let file_key = paths::name_key(&format!("{candidate}{LEAF_EXTENSION}"));
            let taken = entries.iter().any(|e| {
                let key = paths::name_key(&e.name);
                (key == dir_key && own_key.as_ref() != Some(&key)) || key == file_key
            });
            if !taken {
                return Ok(paths::join(dir, &candidate));
            }
        }
        Err(PinkhaError::InvalidOperation(format!(
            "no free name for `{stem}` in `{dir}`"
        )))
    }

    /// Hands an item of the compost to the system trash (decision of
    /// 2026-12-16: Pinkha never deletes a user file). On failure the item
    /// has not moved, and the error says so.
    pub(crate) fn send_to_trash(&self, path: &str) -> Result<(), PinkhaError> {
        self.fs
            .move_to_trash(path)
            .map(|_| ())
            .map_err(|e| PinkhaError::TrashUnavailable {
                path: path.to_string(),
                detail: e.to_string(),
            })
    }

    /// Moves a file or a folder. A change of case only goes through a
    /// temporary name, or a case-insensitive volume would see no change (§ 3.4).
    pub(crate) fn move_path(&self, from: &str, to: &str) -> Result<(), PinkhaError> {
        if from == to {
            return Ok(());
        }
        if paths::name_key(from) == paths::name_key(to) {
            let temp = paths::join(
                paths::parent(to),
                &format!(".pinkha-rename-{}", Uuid::new_v4().simple()),
            );
            self.fs.rename(from, &temp)?;
            self.fs.rename(&temp, to)?;
        } else {
            self.fs.rename(from, to)?;
        }
        Ok(())
    }

    /// Writes a leaf, from its previous source when there is one, then
    /// indexes what was written. Returns the record.
    pub(crate) fn write_leaf_file(&self, plan: LeafWrite<'_>) -> Result<LeafRecord, PinkhaError> {
        let LeafWrite {
            path,
            leaf,
            mut previous,
            place,
            deleted_at,
            ctx,
            row,
        } = plan;
        let known = self.index.leaf(leaf.id)?;
        if let Some(previous) = previous.as_mut()
            && (!previous.has_stored_id || known.as_ref().is_some_and(|r| !r.has_stored_id))
        {
            previous.source.claim_id();
        }
        let links = self.links(Some(leaf.id));
        let block_refs = previous
            .as_ref()
            .map(|p| p.block_refs.clone())
            .unwrap_or_default();
        let (keys, entries) = match &row {
            Some(row) => {
                let mut keys = row_keys(row.book);
                keys.extend(row.stale_keys.iter().cloned());
                (keys, row_frontmatter(row.book, row.values, &links))
            }
            None => (vec![], vec![]),
        };
        let stem = paths::leaf_stem(paths::file_name(&path)).unwrap_or(UNTITLED);
        let text = write_leaf(
            &leaf,
            &WriteContext {
                file_stem: stem,
                zone: self.zone,
                links: &links,
                block_refs: &block_refs,
                previous: previous.as_ref().map(|p| &p.source),
                deleted_at: deleted_at.as_deref(),
                row: row.as_ref().map(|_| RowFrontmatter {
                    keys: &keys,
                    entries: &entries,
                }),
            },
        );
        let unchanged = previous.as_ref().is_some_and(|p| p.source.text() == text)
            && self.fs.kind(&path)? == Some(super::EntryKind::File);
        if !unchanged {
            // Written only over the bytes it was rewritten from: a file
            // changed in between (another app, another device) is not
            // overwritten (§ 4.3). The host checks inside its coordinated
            // write, where no one else can change it.
            let expected = previous
                .as_ref()
                .map(|p| Fingerprint::of(p.source.text().as_bytes()));
            if let Err(e) = self
                .fs
                .write_atomic_if(&path, text.as_bytes(), expected.as_ref())
            {
                if matches!(VaultCondition::of(&e), Some(VaultCondition::Changed { .. })) {
                    return Err(PinkhaError::Conflict { leaf_id: leaf.id });
                }
                return Err(e.into());
            }
            self.written.borrow_mut().push((
                leaf.id,
                previous
                    .as_ref()
                    .map(|p| fingerprint(p.source.text()))
                    .unwrap_or_default(),
                fingerprint(&text),
            ));
        }
        let parsed = self.parse_text(&text, &path, &path, &ctx, Some(leaf.id))?;
        let mut map = HashMap::new();
        zip_block_ids(&parsed.leaf.blocks, &leaf.blocks, &mut map);
        self.index
            .set_block_ids(leaf.id, &fingerprint(&text), &map)?;
        let updated_at = match (&known, unchanged) {
            (Some(record), true) => record.updated_at.clone(),
            _ => now(),
        };
        let created = known
            .as_ref()
            .map(|r| r.created_at.clone())
            .unwrap_or_else(now);
        let (mut record, targets) = self.record_from(
            &parsed,
            &text,
            &path,
            place,
            &ctx,
            deleted_at.or_else(|| parsed.deleted_at.clone()),
            &updated_at,
            &created,
        )?;
        record.id_path = path.clone();
        self.index.put_leaf(&record)?;
        self.index_links(record.id, &targets)?;
        self.cache_passages(&leaf.blocks)?;
        Ok(record)
    }

    /// The index record of a parsed file, and the leaves and books it links
    /// to. Its blocks' text, too big for a record, is put aside on the way.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_from(
        &self,
        parsed: &ParsedLeaf,
        text: &str,
        path: &str,
        place: Place,
        ctx: &Ctx,
        deleted_at: Option<String>,
        updated_at: &str,
        created_fallback: &str,
    ) -> Result<(LeafRecord, Vec<Uuid>), PinkhaError> {
        let leaf = &parsed.leaf;
        self.index
            .set_block_texts(leaf.id, &BlockText::of_blocks(&leaf.blocks))?;
        let mut targets = Vec::new();
        link_targets(&leaf.blocks, &mut targets);
        let mut row_values = HashMap::new();
        // A book whose `.base` is a placeholder gives its rows no values
        // until it downloads; the rows themselves are still read. So does
        // one whose `.base` left since its folder was last refreshed.
        let schema = match ctx.book {
            Some(book_id) => match self.book_schema(book_id) {
                Ok(schema) => schema,
                Err(e) if super::scan::met_placeholder(&e) => None,
                Err(PinkhaError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e),
            },
            None => None,
        };
        if let Some(book) = schema {
            let links = self.links(Some(leaf.id));
            let read = read_row(&book, &parsed.frontmatter, &leaf.title, &links, self.zone);
            for (column, value) in read.values {
                let is_title = book
                    .properties
                    .iter()
                    .any(|p| p.id == column && p.type_ == PropertyType::Title);
                if is_title {
                    continue;
                }
                if let PropertyValue::Relation(ids) = &value {
                    for id in ids {
                        if !targets.contains(id) {
                            targets.push(*id);
                        }
                    }
                }
                row_values.insert(column, value);
            }
        }
        let record = LeafRecord {
            id: leaf.id,
            path: path.to_string(),
            place,
            has_stored_id: parsed.has_stored_id,
            id_path: path.to_string(),
            shelf_id: ctx.shelf,
            parent_leaf_id: ctx.parent,
            book_id: ctx.book,
            title: leaf.title.clone(),
            cover: leaf.cover.clone(),
            icon: leaf.icon.clone(),
            created_at: leaf
                .created_at
                .clone()
                .filter(|c| !c.is_empty())
                .unwrap_or_else(|| created_fallback.to_string()),
            published_at: leaf.published_at.clone(),
            updated_at: updated_at.to_string(),
            pinned_at: leaf.pinned_at.clone(),
            manual_order: leaf.manual_order,
            notion_id: leaf.notion_id.clone(),
            deleted_at: match place {
                Place::Live => None,
                Place::Compost => Some(deleted_at.unwrap_or_else(|| updated_at.to_string())),
            },
            body_text: body_text(&leaf.blocks),
            tags: all_tags(&leaf.blocks, &parsed.frontmatter),
            files: crate::application::asset_files::block_files(&leaf.blocks).all(),
            row_values,
            fingerprint: fingerprint(text),
            origin_dir: None,
            available: true,
            claimed_id: None,
        };
        Ok((record, targets))
    }

    /// Writes the cached text of the verse blocks to `.pinkha/passages/`
    /// (§ 2.6, O4), so the next read gives the passage back.
    fn cache_passages(&self, blocks: &[Block]) -> Result<(), PinkhaError> {
        for block in blocks {
            if let BlockContent::Verse {
                reference,
                passage: Some(passage),
            } = &block.content
            {
                let path = passage_path(self.passages_dir, reference);
                let json = serde_json::to_string(&CachedPassage {
                    reference: reference.clone(),
                    passage: passage.clone(),
                })?;
                // A cache: failing to fill it never fails the save.
                if self.cache.read(&path).ok().as_deref() != Some(json.as_str()) {
                    let _ = self.cache.write_atomic(&path, &json);
                }
            }
            self.cache_passages(&block.children)?;
        }
        Ok(())
    }

    /// Runs `op`, which moves files, then rewrites every leaf whose links
    /// pointed at `affected` (§ 5.4). The linking files are read **before**
    /// the move, while their links still resolve; written after, the codec
    /// re-encodes exactly the blocks whose target changed name.
    pub(crate) fn with_backlinks<T>(
        &self,
        affected: &[Uuid],
        exclude: &[Uuid],
        op: impl FnOnce() -> Result<T, PinkhaError>,
    ) -> Result<T, PinkhaError> {
        let mut before = Vec::new();
        for id in self.index.sources_linking_to(affected)? {
            if exclude.contains(&id) {
                continue;
            }
            if let Some(record) = self.index.leaf(id)?.filter(|r| r.place == Place::Live) {
                before.push((id, self.parse_record(&record)?));
            }
        }
        let out = op()?;
        for (id, parsed) in before {
            let Some(record) = self.index.leaf(id)?.filter(|r| r.place == Place::Live) else {
                continue;
            };
            let schema = match record.book_id {
                Some(book) => self.book_schema(book)?,
                None => None,
            };
            let row = schema.as_ref().map(|book| RowWrite {
                book,
                values: &record.row_values,
                stale_keys: vec![],
            });
            self.write_leaf_file(LeafWrite {
                path: record.path.clone(),
                leaf: parsed.leaf.clone(),
                previous: Some(parsed),
                place: Place::Live,
                deleted_at: None,
                ctx: Ctx::of(&record),
                row,
            })?;
        }
        Ok(out)
    }

    /// True when a file stem still suits a title: the same name, or the same
    /// with a duplicate suffix.
    pub(crate) fn stem_suits(current: &str, wanted: &str) -> bool {
        current == wanted || without_duplicate_suffix(current) == Some(wanted)
    }
}

/// `derived → kept` for every block whose id the next read would change.
fn zip_block_ids(derived: &[Block], kept: &[Block], map: &mut HashMap<Uuid, Uuid>) {
    for (d, k) in derived.iter().zip(kept) {
        if d.id != k.id {
            map.insert(d.id, k.id);
        }
        zip_block_ids(&d.children, &k.children, map);
    }
}
