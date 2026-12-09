//! Re-importing what was already imported (PRO-235).
//!
//! The import used to forget where its leaves came from: the Notion → Pinkha
//! id map only lived in memory for one run, so a second import created every
//! page again. Imported leaves and books now carry their normalised Notion id
//! (`Leaf::notion_id`, `Book::notion_id`), and each page goes through
//! [`claim_leaf`] before anything is written:
//!
//! ```text
//!   found in the library?   no  → create it, remember it was created
//!                           yes → the user's policy decides
//!                                   Update → same leaf, content replaced
//!                                   Skip   → same leaf, left untouched
//! ```
//!
//! The policy is the user's choice, asked by the app before the import
//! starts (author's decision, 2026-12-09).
//!
//! What this module guards against, found while mapping the import:
//!
//! - **Cancelling must not destroy what the user already had.** The rollback
//!   used to purge every leaf in the run's id map. With Update, that map holds
//!   existing leaves too; [`Reimport`] keeps the ids this run *created*, and
//!   only those are purged.
//! - **Updating must replace blocks, not append.** The caller assigns the
//!   fetched blocks instead of extending them.

use std::collections::HashSet;
use std::sync::Mutex;

use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::application::repository::LeafRepository;
use crate::domain::leaf::{InlineText, Leaf};

use super::mentions::normalize_notion_id;

/// What to do with a page or database that was already imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReimportPolicy {
    /// Notion is the source: title, content, cover and icon (when Notion has
    /// them) are replaced. What belongs to Pinkha is kept: shelf, pin, manual
    /// order, publish date, lock.
    #[default]
    Update,
    /// Already-imported items are left as they are; only new ones arrive.
    Skip,
}

/// The decision for one Notion page or database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resolution {
    Create,
    Update(Uuid),
    Skip(Uuid),
}

/// Pure decision: what the library already holds, and the user's policy.
pub(crate) fn resolve(found: Option<Uuid>, policy: ReimportPolicy) -> Resolution {
    match (found, policy) {
        (None, _) => Resolution::Create,
        (Some(id), ReimportPolicy::Update) => Resolution::Update(id),
        (Some(id), ReimportPolicy::Skip) => Resolution::Skip(id),
    }
}

/// The policy of one import run, and what that run created.
pub(crate) struct Reimport {
    pub policy: ReimportPolicy,
    created: Mutex<HashSet<Uuid>>,
}

impl Reimport {
    pub fn new(policy: ReimportPolicy) -> Self {
        Self {
            policy,
            created: Mutex::new(HashSet::new()),
        }
    }

    pub fn mark_created(&self, id: Uuid) {
        self.created
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id);
    }

    #[cfg(test)]
    pub fn was_created(&self, id: Uuid) -> bool {
        self.created
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&id)
    }

    /// Everything this run created — what a cancellation may purge.
    pub fn created_ids(&self) -> Vec<Uuid> {
        self.created
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .copied()
            .collect()
    }
}

/// What [`claim_leaf`] did with a Notion page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Claim {
    /// A new leaf: decorate it and fill it.
    Created(Uuid),
    /// An existing leaf, to refresh from Notion.
    Updating(Uuid),
    /// An existing leaf the user chose to leave alone.
    Skipped(Uuid),
}

impl Claim {
    pub fn id(self) -> Uuid {
        match self {
            Claim::Created(id) | Claim::Updating(id) | Claim::Skipped(id) => id,
        }
    }

    /// Whether the caller should fetch and write Notion content.
    pub fn writes(self) -> bool {
        !matches!(self, Claim::Skipped(_))
    }
}

/// Finds or creates the leaf for one Notion page, according to the policy.
///
/// - `notion_id` may be in any form Notion hands out (with or without
///   dashes); it is normalised before lookup and storage.
/// - `parent` is `Some` for a page nested in another page: an updated leaf is
///   re-attached to that parent, as a fresh one is. `None` (a database row or
///   a page picked on its own) keeps an existing leaf where the user put it.
/// - `created_at` carries Notion's `created_time`, used only on creation.
///
/// New leaves are locked, as every import has always been: the user reads
/// content they did not write before editing it. An updated leaf keeps the
/// lock state the user left it in.
pub(crate) fn claim_leaf(
    docs: &(dyn LeafRepository + Send + Sync),
    reimport: &Reimport,
    notion_id: &str,
    title: Vec<InlineText>,
    created_at: &str,
    parent: Option<Uuid>,
) -> Result<Claim, PinkhaError> {
    let key = normalize_notion_id(notion_id);
    match resolve(docs.find_by_notion_id(&key)?, reimport.policy) {
        Resolution::Create => {
            let mut leaf = Leaf::new(title);
            leaf.notion_id = Some(key);
            leaf.locked = true;
            leaf.parent_leaf_id = parent;
            if !created_at.is_empty() {
                leaf.created_at = Some(created_at.to_string());
            }
            docs.save(&leaf)?;
            reimport.mark_created(leaf.id);
            Ok(Claim::Created(leaf.id))
        }
        Resolution::Update(id) => {
            let mut leaf = docs.load(id)?;
            leaf.title = title;
            if parent.is_some() {
                leaf.parent_leaf_id = parent;
            }
            docs.save(&leaf)?;
            Ok(Claim::Updating(id))
        }
        Resolution::Skip(id) => Ok(Claim::Skipped(id)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::sqlite_leaf_store::SqliteLeafStore;

    fn title(s: &str) -> Vec<InlineText> {
        vec![InlineText {
            content: s.to_string(),
            styles: vec![],
        }]
    }

    fn plain(leaf: &Leaf) -> String {
        leaf.title.iter().map(|t| t.content.as_str()).collect()
    }

    #[test]
    fn resolve_creates_what_was_never_imported() {
        assert_eq!(resolve(None, ReimportPolicy::Update), Resolution::Create);
        assert_eq!(resolve(None, ReimportPolicy::Skip), Resolution::Create);
    }

    #[test]
    fn resolve_follows_the_policy_for_what_exists() {
        let id = Uuid::new_v4();
        assert_eq!(
            resolve(Some(id), ReimportPolicy::Update),
            Resolution::Update(id)
        );
        assert_eq!(
            resolve(Some(id), ReimportPolicy::Skip),
            Resolution::Skip(id)
        );
    }

    /// The bug itself: two imports of the same page give one leaf.
    #[test]
    fn importing_twice_gives_one_leaf() {
        let docs = SqliteLeafStore::in_memory().unwrap();
        let first = Reimport::new(ReimportPolicy::Update);
        let a = claim_leaf(&docs, &first, "AB-cd", title("Page"), "", None).unwrap();
        let second = Reimport::new(ReimportPolicy::Update);
        let b = claim_leaf(&docs, &second, "abcd", title("Page"), "", None).unwrap();

        assert!(matches!(a, Claim::Created(_)));
        assert_eq!(b, Claim::Updating(a.id()));
        assert_eq!(docs.list().unwrap().len(), 1);
    }

    #[test]
    fn a_created_leaf_carries_its_origin_and_is_locked() {
        let docs = SqliteLeafStore::in_memory().unwrap();
        let run = Reimport::new(ReimportPolicy::Update);
        let claim = claim_leaf(
            &docs,
            &run,
            "AB-cd",
            title("Page"),
            "2020-01-02T03:04:05Z",
            None,
        )
        .unwrap();
        let leaf = docs.load(claim.id()).unwrap();
        assert_eq!(leaf.notion_id.as_deref(), Some("abcd"));
        assert!(leaf.locked);
        assert_eq!(leaf.created_at.as_deref(), Some("2020-01-02T03:04:05Z"));
        assert!(run.was_created(claim.id()));
    }

    /// Update refreshes what comes from Notion and keeps what belongs to
    /// Pinkha: the shelf, the pin, the order, the lock the user chose.
    #[test]
    fn update_keeps_what_belongs_to_pinkha() {
        let docs = SqliteLeafStore::in_memory().unwrap();
        let first = Reimport::new(ReimportPolicy::Update);
        let id = claim_leaf(&docs, &first, "abcd", title("Ancien titre"), "", None)
            .unwrap()
            .id();
        let shelf = Uuid::new_v4();
        let mut leaf = docs.load(id).unwrap();
        leaf.shelf_id = Some(shelf);
        leaf.pinned_at = Some("2026-12-01T00:00:00Z".into());
        leaf.manual_order = Some(3);
        leaf.locked = false;
        docs.save(&leaf).unwrap();

        let again = Reimport::new(ReimportPolicy::Update);
        claim_leaf(&docs, &again, "abcd", title("Nouveau titre"), "", None).unwrap();

        let leaf = docs.load(id).unwrap();
        assert_eq!(plain(&leaf), "Nouveau titre");
        assert_eq!(leaf.shelf_id, Some(shelf));
        assert_eq!(leaf.pinned_at.as_deref(), Some("2026-12-01T00:00:00Z"));
        assert_eq!(leaf.manual_order, Some(3));
        assert!(!leaf.locked, "the user's unlock survives a re-import");
        assert!(!again.was_created(id), "an updated leaf is not purgeable");
    }

    #[test]
    fn skip_leaves_the_existing_leaf_untouched() {
        let docs = SqliteLeafStore::in_memory().unwrap();
        let first = Reimport::new(ReimportPolicy::Update);
        let id = claim_leaf(&docs, &first, "abcd", title("Mon titre"), "", None)
            .unwrap()
            .id();

        let skip = Reimport::new(ReimportPolicy::Skip);
        let claim = claim_leaf(&docs, &skip, "abcd", title("Titre Notion"), "", None).unwrap();

        assert_eq!(claim, Claim::Skipped(id));
        assert!(!claim.writes());
        assert_eq!(plain(&docs.load(id).unwrap()), "Mon titre");
        assert!(skip.created_ids().is_empty());
    }

    /// A nested page moves under its current parent; a top-level one stays
    /// where the user filed it.
    #[test]
    fn update_reattaches_nested_pages_only() {
        let docs = SqliteLeafStore::in_memory().unwrap();
        let run = Reimport::new(ReimportPolicy::Update);
        let parent = Uuid::new_v4();
        let id = claim_leaf(&docs, &run, "child", title("Enfant"), "", Some(parent))
            .unwrap()
            .id();
        assert_eq!(docs.load(id).unwrap().parent_leaf_id, Some(parent));

        let new_parent = Uuid::new_v4();
        claim_leaf(&docs, &run, "child", title("Enfant"), "", Some(new_parent)).unwrap();
        assert_eq!(docs.load(id).unwrap().parent_leaf_id, Some(new_parent));

        claim_leaf(&docs, &run, "child", title("Enfant"), "", None).unwrap();
        assert_eq!(docs.load(id).unwrap().parent_leaf_id, Some(new_parent));
    }

    /// A composted copy is one the user threw away: a re-import brings a
    /// fresh leaf instead of updating the one in the Compost.
    #[test]
    fn a_composted_copy_is_not_reused() {
        let docs = SqliteLeafStore::in_memory().unwrap();
        let run = Reimport::new(ReimportPolicy::Update);
        let first = claim_leaf(&docs, &run, "abcd", title("Page"), "", None)
            .unwrap()
            .id();
        docs.delete(first).unwrap();

        let again = Reimport::new(ReimportPolicy::Update);
        let second = claim_leaf(&docs, &again, "abcd", title("Page"), "", None).unwrap();
        assert!(matches!(second, Claim::Created(id) if id != first));
    }
}
