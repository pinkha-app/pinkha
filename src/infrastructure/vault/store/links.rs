//! Links answered from the index: the [`VaultLinks`] the leaf codec reads
//! and writes with, and the [`RelationLinks`] of the book codec (§ 5.3).

use uuid::Uuid;

use super::fs::VaultFileSystem;
use super::index::{Index, LeafRecord};
use super::paths::{self, LEAF_EXTENSION};
use crate::domain::verse::VersePassage;
use crate::infrastructure::vault::book_format::RelationLinks;
use crate::infrastructure::vault::leaf_format::{LinkTarget, LinkedLeaf, VaultLinks};

/// The index, seen from one leaf (`current`): only that leaf's sub-pages
/// are sub-pages (§ 2.2).
pub struct IndexLinks<'a> {
    pub index: &'a Index,
    /// Where the verse passages are cached (§ 2.6, O4): the app's caches,
    /// or the vault's `.pinkha/` for a store opened without them.
    pub cache: &'a dyn VaultFileSystem,
    pub passages_dir: &'a str,
    pub current: Option<Uuid>,
    /// Where to note the names that resolved to nothing (`unresolved_links`,
    /// PHASE-2-VAULT-APP § 7.1); `None` when the caller does not index them.
    pub misses: Option<&'a std::cell::RefCell<std::collections::BTreeSet<String>>>,
}

/// The passages folder inside the vault, for a store opened without a
/// cache of its own (tools, tests): `.pinkha/passages`.
pub const VAULT_PASSAGES_DIR: &str = ".pinkha/passages";
/// The passages folder inside the app's caches (PHASE-2-VAULT-APP § 10:
/// a cache never travels through iCloud).
pub const CACHE_PASSAGES_DIR: &str = "passages";

/// Where a verse passage is cached in `dir` (§ 2.6, O4).
pub fn passage_path(dir: &str, reference: &str) -> String {
    let key = Uuid::new_v5(&Uuid::NAMESPACE_URL, reference.as_bytes());
    format!("{dir}/{}.json", key.simple())
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CachedPassage {
    pub reference: String,
    pub passage: VersePassage,
}

impl IndexLinks<'_> {
    /// Obsidian's resolution, simplified: a path names the file at that path;
    /// a bare name names the leaf of that name, the one nearest the root when
    /// several share it.
    fn resolve(&self, target: &str) -> Option<LeafRecord> {
        let target = target.trim().trim_start_matches('/');
        let target = target.strip_suffix(LEAF_EXTENSION).unwrap_or(target);
        if target.is_empty() {
            return None;
        }
        let name = paths::file_name(target);
        let found = self.resolve_name(target, name);
        if found.is_none() {
            self.missed(name);
        }
        found
    }

    fn missed(&self, name: &str) {
        if let Some(misses) = self.misses {
            misses.borrow_mut().insert(paths::name_key(name));
        }
    }

    fn resolve_name(&self, target: &str, name: &str) -> Option<LeafRecord> {
        let mut candidates = self
            .index
            .live_leaves_with_stem(&paths::name_key(name))
            .ok()?;
        if target.contains('/') {
            let wanted = paths::name_key(target);
            let suffix = format!("/{wanted}");
            candidates.retain(|r| {
                let key = paths::name_key(paths::subpage_dir(&r.path));
                key == wanted || key.ends_with(&suffix)
            });
        }
        candidates.sort_by(|a, b| {
            a.path
                .matches('/')
                .count()
                .cmp(&b.path.matches('/').count())
                .then_with(|| a.path.cmp(&b.path))
        });
        candidates.into_iter().next()
    }

    fn is_subpage(&self, record: &LeafRecord) -> bool {
        self.current.is_some() && record.parent_leaf_id == self.current
    }

    /// The shortest path that names a live leaf (§ 5.3).
    fn shortest_path(&self, record: &LeafRecord) -> String {
        let stem = paths::leaf_stem(paths::file_name(&record.path)).unwrap_or_default();
        let unique = self
            .index
            .live_leaves_with_stem(&paths::name_key(stem))
            .map(|found| found.len() <= 1)
            .unwrap_or(false);
        let path = if unique {
            stem.to_string()
        } else {
            paths::subpage_dir(&record.path).to_string()
        };
        // `[[x.md]]` names the file `x.md` (title `x`): a leaf titled
        // `x.md` is linked with its extension, `[[x.md.md]]`.
        if path.to_lowercase().ends_with(LEAF_EXTENSION) {
            format!("{path}{LEAF_EXTENSION}")
        } else {
            path
        }
    }

    fn live_leaf(&self, id: Uuid) -> Option<LeafRecord> {
        self.index
            .leaf(id)
            .ok()
            .flatten()
            .filter(|r| r.place == super::index::Place::Live)
    }
}

impl VaultLinks for IndexLinks<'_> {
    fn leaf_by_target(&self, target: &str) -> Option<LinkedLeaf> {
        let record = self.resolve(target)?;
        Some(LinkedLeaf {
            id: record.id,
            title: record.title_text(),
            is_subpage: self.is_subpage(&record),
        })
    }

    fn book_by_target(&self, target: &str) -> Option<Uuid> {
        let name = paths::file_name(target.trim());
        let found = self
            .index
            .live_books_with_base(&paths::name_key(name))
            .ok()?;
        let id = found.first().map(|b| b.id);
        if id.is_none() {
            self.missed(name);
        }
        id
    }

    fn passage(&self, reference: &str) -> Option<VersePassage> {
        let text = self
            .cache
            .read(&passage_path(self.passages_dir, reference))
            .ok()?;
        let cached: CachedPassage = serde_json::from_str(&text).ok()?;
        (cached.reference == reference).then_some(cached.passage)
    }

    fn leaf_target(&self, id: Uuid) -> Option<LinkTarget> {
        let record = self.live_leaf(id)?;
        Some(LinkTarget {
            path: self.shortest_path(&record),
            title: record.title_text(),
            is_subpage: self.is_subpage(&record),
        })
    }

    fn book_target(&self, id: Uuid) -> Option<String> {
        let record = self.index.book(id).ok().flatten()?;
        (record.place == super::index::Place::Live)
            .then(|| paths::file_name(&record.base_path).to_string())
    }
}

impl RelationLinks for IndexLinks<'_> {
    fn link_target(&self, leaf_id: Uuid) -> Option<String> {
        self.leaf_target(leaf_id).map(|t| t.path)
    }

    fn resolve_link(&self, target: &str) -> Option<Uuid> {
        self.resolve(target).map(|r| r.id)
    }
}
