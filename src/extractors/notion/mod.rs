// ── Notion extractor ──────────────────────────────────────────────────────────
//
// Pipeline: OAuth2 token (obtained by Swift) + book ID
//   → GET /v1/databases/{id}          (schema: properties + title)
//   → POST /v1/databases/{id}/query   (entries, paginated)
//   → GET /v1/blocks/{page_id}/children (block content, paginated)
//   → map → persist via LeafRepository + BookRepository

mod assets;
pub mod client;
pub(crate) mod diagnostics;
pub mod mapper;
mod mentions;
pub mod option_colors;
mod reimport;
use self::reimport::{Claim, Reimport, claim_leaf};
pub mod schema;

pub use mentions::{normalize_notion_id, rewrite_notion_mentions, rewrite_notion_mentions_logged};
pub use reimport::ReimportPolicy;

use self::assets::{download_cover, download_or_keep_icon, notion_icon_identifier};

use std::collections::HashMap;
use std::sync::Mutex;

use futures_util::{StreamExt, stream};

use crate::domain::table::Cell;
use uuid::Uuid;

use crate::application::book_repository::BookRepository;
use crate::application::book_use_cases;
use crate::application::repository::LeafRepository;
use crate::application::shelf_repository::ShelfRepository;
use crate::application::use_cases;
use crate::domain::book::{PAGE_LINK_PROPERTY, Property, PropertyType, PropertyValue};
use crate::domain::leaf::InlineText;
use crate::domain::parser::parse_inline;
use crate::extractors::traits::Extractor;
use crate::extractors::{ExtractorError, ImportResult};
use crate::infrastructure::no_op_unit_of_work::NoOpUnitOfWork;

/// How many pages have their content fetched concurrently during an
/// import. The Notion API allows ~3 requests/second on average — a wider
/// window only produces 429s that the retry/backoff then sleeps through,
/// cancelling the gain.
const IMPORT_CONCURRENCY: usize = 3;

use self::client::NotionClient;
use self::mapper::{
    extract_book_id, map_block, map_block_color, map_option_colors, map_property_type,
    map_property_value, table_rows, with_table_rows,
};
use self::schema::NotionPagePropValue;

// ── Config ────────────────────────────────────────────────────────────────────

/// Input required to run a Notion import.
///
/// `token` is a bearer token — either an OAuth2 access token obtained via the
/// public integration flow or a private integration token (`secret_xxx`).
/// Swift handles the OAuth2 browser dance; Rust only receives the final token.
pub struct NotionConfig {
    /// Bearer token for the Notion API.
    pub token: String,
    /// ID (32-char hex) or URL of the Notion book to import.
    pub book_id: String,
    /// Absolute path to an existing directory where page covers will be
    /// downloaded. When `None`, covers are stored as their original URL —
    /// fine for external covers, but Notion-hosted ones expire after ~1h.
    pub covers_dir: Option<String>,
    /// What to do with pages and databases already imported (PRO-235).
    pub policy: ReimportPolicy,
}

// ── Extractor ─────────────────────────────────────────────────────────────────

pub struct NotionExtractor;

impl NotionExtractor {
    pub fn new() -> Self {
        Self
    }
}

/// Public summary of a Notion book, returned by [`list_books`] for
/// the picker UI. Plain title and emoji-or-`None` icon — no rich text
/// gymnastics for the caller, the renderer just slots them into a row.
pub struct NotionDatabaseSummary {
    /// 32-char hex ID (dashed UUID format, matches how `import_from_notion`
    /// expects to receive it).
    pub id: String,
    /// Concatenated plain-text title runs. Empty string when the book
    /// has no title.
    pub title: String,
    /// Emoji icon if any (`"📚"`). Image icons aren't yet surfaced — the
    /// picker falls back to a generic book icon when this is `None`.
    pub icon_emoji: Option<String>,
    /// ISO 8601 last-edited timestamp from Notion (`"2026-06-01T…"`). The
    /// picker sorts recent-first; an empty string sorts to the bottom.
    pub last_edited: String,
}

/// Public summary of a Notion *page* (i.e. a non-database leaf), returned
/// by [`list_pages`] for the picker UI. Pages whose parent is a database
/// row are filtered out — those should be imported via the book path so
/// their typed properties land in a Pinkha Book row.
pub struct NotionPageSummary {
    /// 32-char hex ID (dashed UUID format).
    pub id: String,
    /// Concatenated plain-text title. Falls back to `"Untitled"` when
    /// the page has no title property or it's empty.
    pub title: String,
    pub icon_emoji: Option<String>,
    pub last_edited: String,
}

/// Lists every Notion book the supplied OAuth token can see. Used by the
/// Swift picker so the user no longer needs to copy-paste each book URL.
pub async fn list_books(token: &str) -> Result<Vec<NotionDatabaseSummary>, ExtractorError> {
    let client = NotionClient::new(token)?;
    let hits = client.list_accessible_books().await?;
    let mut summaries: Vec<NotionDatabaseSummary> = hits
        .into_iter()
        .map(|hit| {
            let title: String = hit
                .title
                .iter()
                .map(|run| run.plain_text.as_str())
                .collect();
            let icon_emoji = match hit.icon {
                Some(schema::NotionPageIcon::Emoji { emoji }) => Some(emoji),
                _ => None,
            };
            NotionDatabaseSummary {
                id: hit.id,
                title,
                icon_emoji,
                last_edited: hit.last_edited_time,
            }
        })
        .collect();
    // Recent-first ordering by ISO 8601 timestamp — string comparison works
    // because the format is fixed-width with leading zeros.
    summaries.sort_by(|a, b| b.last_edited.cmp(&a.last_edited));
    Ok(summaries)
}

/// 2025-09-03 picker path : merges the legacy `object: book` search
/// with the new `object: data_source` search so multi-source books
/// that the legacy filter misses come back in.
///
/// Strategy :
///   1. Call the legacy `list_accessible_books` — captures every
///      DB created under the old contract.
///   2. Call the new `list_accessible_data_sources` (per-request
///      `Notion-Version: 2025-09-03` header).
///   3. For each data source, derive its wrapping book id from
///      `parent.database_id`. Add to the union only if the legacy
///      pass didn't already pick it up — legacy wins on dupes
///      because its `title` is richer (rich-text vs plain string).
///
/// The returned `id`s are always book UUIDs, which keeps the
/// existing legacy `import_from_notion` flow usable as-is. SOLID :
/// extend, don't modify ; the original `list_books` is left
/// untouched for any caller that wants the strict legacy behaviour.
pub async fn list_books_v2025(token: &str) -> Result<Vec<NotionDatabaseSummary>, ExtractorError> {
    let client = NotionClient::new(token)?;

    let mut by_id: std::collections::HashMap<String, NotionDatabaseSummary> =
        std::collections::HashMap::new();

    // ── 1. Legacy book hits ──────────────────────────────────────────
    for hit in client.list_accessible_books().await? {
        let title: String = hit
            .title
            .iter()
            .map(|run| run.plain_text.as_str())
            .collect();
        let icon_emoji = match hit.icon {
            Some(schema::NotionPageIcon::Emoji { emoji }) => Some(emoji),
            _ => None,
        };
        by_id.insert(
            hit.id.clone(),
            NotionDatabaseSummary {
                id: hit.id,
                title,
                icon_emoji,
                last_edited: hit.last_edited_time,
            },
        );
    }

    // ── 2. v2025 data source hits — best-effort, soft-fail ──────────────
    // We tolerate a Notion outage / unexpected response on the new
    // endpoint and still return the legacy results. The user sees no
    // worse than the original picker if the v2025 call fails.
    if let Ok(data_sources) = client.list_accessible_data_sources().await {
        for ds in data_sources {
            let book_id = match ds.parent {
                schema::NotionDataSourceParent::DatabaseId { database_id } => database_id,
                schema::NotionDataSourceParent::Unknown => continue,
            };
            if by_id.contains_key(&book_id) {
                continue;
            }
            let icon_emoji = match ds.icon {
                Some(schema::NotionPageIcon::Emoji { emoji }) => Some(emoji),
                _ => None,
            };
            by_id.insert(
                book_id.clone(),
                NotionDatabaseSummary {
                    id: book_id,
                    title: ds.name,
                    icon_emoji,
                    last_edited: ds.last_edited_time,
                },
            );
        }
    }

    // ── 3. Walk accessible pages for `child_database` blocks ────────────
    // Notion's `object: book` search doesn't recurse into pages
    // — it only returns top-level books the integration was
    // granted direct access to. DBs created as `child_database`
    // blocks inside a shared page never appear. We close the gap by
    // listing every accessible page and walking its block tree.
    if let Ok(pages) = client.list_accessible_pages().await {
        for page in pages {
            if let Ok(child_books) = client.list_child_databases_in_page(&page.id).await {
                for (book_id, title) in child_books {
                    if by_id.contains_key(&book_id) {
                        continue;
                    }
                    by_id.insert(
                        book_id.clone(),
                        NotionDatabaseSummary {
                            id: book_id,
                            title,
                            icon_emoji: None,
                            last_edited: page.last_edited_time.clone(),
                        },
                    );
                }
            }
        }
    }

    let mut summaries: Vec<NotionDatabaseSummary> = by_id.into_values().collect();
    summaries.sort_by(|a, b| b.last_edited.cmp(&a.last_edited));
    Ok(summaries)
}

/// Lists every standalone Notion page the OAuth token can see.
///
/// "Standalone" = the page's `parent.type` is not `database_id`. Pages
/// whose parent is a database are *rows* in disguise — they belong to
/// the database-import path so their typed properties survive. The
/// picker calls this for the second list section ("Pages") shown
/// alongside the existing "Databases" section.
pub async fn list_pages(token: &str) -> Result<Vec<NotionPageSummary>, ExtractorError> {
    use self::schema::NotionPageParent;
    let client = NotionClient::new(token)?;
    let hits = client.list_accessible_pages().await?;
    let mut summaries: Vec<NotionPageSummary> = hits
        .into_iter()
        .filter(|hit| !hit.archived && !hit.in_trash)
        .filter(|hit| !matches!(hit.parent, Some(NotionPageParent::DatabaseId { .. })))
        .map(|hit| {
            // Title lives in whichever property has `type: title`.
            let title: String = hit
                .properties
                .values()
                .find_map(|v| {
                    if let self::schema::NotionPagePropValue::Title { title } = v {
                        Some(
                            title
                                .iter()
                                .map(|run| run.plain_text.as_str())
                                .collect::<String>(),
                        )
                    } else {
                        None
                    }
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Untitled".to_string());
            let icon_emoji = match hit.icon {
                Some(schema::NotionPageIcon::Emoji { emoji }) => Some(emoji),
                _ => None,
            };
            NotionPageSummary {
                id: hit.id,
                title,
                icon_emoji,
                last_edited: hit.last_edited_time,
            }
        })
        .collect();
    summaries.sort_by(|a, b| b.last_edited.cmp(&a.last_edited));
    Ok(summaries)
}

/// Imports a single Notion page as a standalone Pinkha leaf — no book
/// row, no enclosing database. The page's child_pages recurse through
/// the same machinery as the DB-row import path, so a nested hierarchy
/// is preserved with `parent_leaf_id` links.
///
/// Returns the freshly-created leaf id so the caller can navigate to
/// it after the import. Skipped block counts are aggregated through the
/// returned [`ImportResult`].
pub async fn import_standalone_page(
    token: &str,
    page_id: &str,
    covers_dir: Option<&str>,
    policy: ReimportPolicy,
    docs: &(dyn LeafRepository + Send + Sync),
) -> Result<(Uuid, ImportResult), ExtractorError> {
    let client = NotionClient::new(token)?;
    let reimport = Reimport::new(policy);
    // Pull the full page metadata first — we need it for title, icon
    // and cover before creating the leaf.
    let page = client.get_page(page_id).await?;
    let title = page
        .properties
        .values()
        .find_map(|v| {
            if let self::schema::NotionPagePropValue::Title { title } = v {
                Some(
                    title
                        .iter()
                        .map(|r| r.plain_text.as_str())
                        .collect::<String>(),
                )
            } else {
                None
            }
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Untitled".to_string());

    let notion_to_pinkha: Mutex<HashMap<String, Uuid>> = Mutex::new(HashMap::new());
    let leaf_id = import_child_page(
        &client,
        &page.id,
        &title,
        None,
        docs,
        &notion_to_pinkha,
        covers_dir,
        &reimport,
    )
    .await?;

    // Rewrite Notion mentions inside every leaf we just imported so
    // sibling links resolve to pinkha leaves instead of notion.so URLs.
    let map = notion_to_pinkha
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    for &pinkha_id in map.values() {
        if let Err(err) = rewrite_notion_mentions(docs, pinkha_id, &map) {
            eprintln!("[notion import] mention rewrite failed for {pinkha_id}: {err:?}");
        }
    }

    // Best-effort block count — we don't bubble it back from
    // `import_child_page` today, so report `0` rather than mislead.
    let result = ImportResult {
        app: "Notion",
        book_id: None,
        leaves: map.len(),
        entries: 0,
        blocks: 0,
        skipped: 0,
    };
    Ok((leaf_id, result))
}

impl Default for NotionExtractor {
    fn default() -> Self {
        Self::new()
    }
}

impl Extractor for NotionExtractor {
    type Config = NotionConfig;

    fn app_name(&self) -> &'static str {
        "Notion"
    }

    async fn run(
        &self,
        config: NotionConfig,
        docs: &(dyn LeafRepository + Send + Sync),
        dbs: &(dyn BookRepository + Send + Sync),
        _shelves: &(dyn ShelfRepository + Send + Sync),
    ) -> Result<ImportResult, ExtractorError> {
        // 1. Normalise the book ID.
        // A cancel requested after a previous run must not kill this one.
        crate::extractors::cancel::reset();

        let book_id = extract_book_id(&config.book_id);

        // 2. Build the HTTP client.
        let client = NotionClient::new(&config.token)?;

        // 3. Fetch the book schema.
        let schema = client.get_book(&book_id).await?;
        let book_title = schema.title_plain();

        // 4. Find or create the Pinkha book (PRO-235). A book imported before
        //    carries the database's normalised Notion id; the user's policy
        //    then decides whether its header is refreshed. Its rows are
        //    matched page by page below, whatever the policy: Skip leaves the
        //    existing ones alone but still brings in the new ones.
        let reimport = Reimport::new(config.policy);
        let book_key = normalize_notion_id(&book_id);
        let resolution = reimport::resolve(dbs.find_by_notion_id(&book_key)?, config.policy);

        let title_inlines = vec![InlineText {
            content: book_title,
            styles: vec![],
        }];

        let (pinkha_book_id, book_created) = match resolution {
            reimport::Resolution::Create => {
                // Two synthetic properties are always added first:
                //   - "__pinkha_page__" (Text)  — Pinkha leaf UUID for back-linking
                //   - "Name" (Title)            — the Notion page title
                // Then every Notion property except the built-in "title" type
                // (handled through "Name").
                let mut all_properties = vec![
                    Property::new(PAGE_LINK_PROPERTY, PropertyType::Text),
                    Property::new("Name", PropertyType::Title),
                ];
                for (notion_name, def) in &schema.properties {
                    if def.type_ != "title" {
                        all_properties.push(Property {
                            option_colors: map_option_colors(def),
                            ..Property::new(notion_name.clone(), map_property_type(def))
                        });
                    }
                }
                // Thread Notion's `created_time` (when present) so the home
                // view's sort-by-creation reflects the real Notion date.
                let uow = NoOpUnitOfWork::with_leaves_books(docs, dbs);
                let mut book = if schema.created_time.is_empty() {
                    book_use_cases::create_book(&uow, title_inlines, all_properties)?
                } else {
                    book_use_cases::create_book_with_created_at(
                        &uow,
                        title_inlines,
                        all_properties,
                        schema.created_time.clone(),
                    )?
                };
                book.notion_id = Some(book_key.clone());
                dbs.save(&book)?;
                (book.id, true)
            }
            reimport::Resolution::Update(id) => {
                let mut book = dbs.load(id)?;
                book.title = title_inlines;
                dbs.save(&book)?;
                (id, false)
            }
            reimport::Resolution::Skip(id) => (id, false),
        };

        // 4b. Resolve the property ids the rows are written with, by name, on
        //     the book as it is now: a re-imported book keeps its own ids.
        //     A Notion column the book doesn't have yet is added — new data,
        //     which even Skip brings in.
        let (name_prop_id, page_prop_id, prop_map) = {
            let uow = NoOpUnitOfWork::with_leaves_books(docs, dbs);
            let find = |name: &str| {
                dbs.load(pinkha_book_id)
                    .map(|b| b.properties.iter().find(|p| p.name == name).map(|p| p.id))
            };
            let ensure = |name: &str, kind: PropertyType| -> Result<Uuid, ExtractorError> {
                if let Some(id) = find(name)? {
                    return Ok(id);
                }
                let prop = Property::new(name, kind);
                let id = prop.id;
                book_use_cases::add_property(&uow, pinkha_book_id, prop)?;
                Ok(id)
            };
            let page_prop_id = ensure(PAGE_LINK_PROPERTY, PropertyType::Text)?;
            let name_prop_id = ensure("Name", PropertyType::Title)?;
            // Map from Notion property name → Pinkha property UUID.
            let mut prop_map: HashMap<String, Uuid> = HashMap::new();
            for (notion_name, def) in &schema.properties {
                if def.type_ == "title" {
                    continue;
                }
                let id = ensure(notion_name, map_property_type(def))?;
                book_use_cases::adopt_option_colors(
                    &uow,
                    pinkha_book_id,
                    id,
                    map_option_colors(def),
                )?;
                prop_map.insert(notion_name.clone(), id);
            }
            (name_prop_id, page_prop_id, prop_map)
        };

        // 5. Carry over the Notion-side cover / icon / description so the
        // imported book opens with the same hero the user configured in
        // Notion. Each field is only applied when Notion has it — a
        // re-import never wipes a cover the user chose in Pinkha. Skip
        // leaves an existing header as it is.
        if !matches!(resolution, reimport::Resolution::Skip(_)) {
            let uow = NoOpUnitOfWork::with_leaves_books(docs, dbs);
            if let Some(cover_url) = schema.cover.as_ref().and_then(|c| c.url()) {
                let _ = book_use_cases::update_book_cover(
                    &uow,
                    pinkha_book_id,
                    Some(cover_url.to_string()),
                );
            }
            if let Some(icon_value) = schema.icon.as_ref().and_then(notion_icon_identifier) {
                let _ = book_use_cases::update_book_icon(&uow, pinkha_book_id, Some(icon_value));
            }
            if !schema.description.is_empty() {
                let desc = schema
                    .description
                    .iter()
                    .map(|r| InlineText {
                        content: r.plain_text.clone(),
                        styles: vec![],
                    })
                    .collect::<Vec<_>>();
                let _ = book_use_cases::update_book_description(&uow, pinkha_book_id, desc);
            }
            // A new book lands locked — Notion data is read-only state we
            // don't want to accidentally edit before the user has reviewed
            // the import. A re-imported one keeps the lock the user chose.
            if book_created {
                let _ = book_use_cases::update_book_locked(&uow, pinkha_book_id, true);
            }
        }

        // 6. Paginate through all Notion pages (rows) and import each one.
        let mut total_leaves: usize = 0;
        let mut total_entries: usize = 0;
        let mut total_blocks: usize = 0;
        let mut total_skipped: usize = 0;

        // Built incrementally as pages are imported. Used in step 7 to rewrite
        // `[label](https://notion.so/...{notion_id})` links so they point to
        // the matching Pinkha leaf instead of staying broken Notion URLs.
        // Behind a `Mutex` because concurrent page fetches materialise child
        // pages (and register them here) in parallel.
        let notion_to_pinkha: Mutex<HashMap<String, Uuid>> = Mutex::new(HashMap::new());

        let mut cursor: Option<String> = None;

        loop {
            let response = client.query_book(&book_id, cursor.as_deref()).await?;

            // Fetch page content (blocks, covers, icons) for up to
            // IMPORT_CONCURRENCY pages at a time. `buffered` yields the
            // results in submission order, so the sequential entry
            // insertions below keep the book rows in Notion's order
            // AND avoid concurrent load-modify-write cycles on the
            // book JSON blob (`add_entry_with_leaf` reads the
            // whole book, pushes a row, and saves it back — racing
            // two of those would drop rows).
            // Materialised into a Vec first: `buffered` over an iterator
            // of already-constructed futures sidesteps the higher-ranked
            // lifetime bound rustc can't prove for a closure returning a
            // borrow-carrying future.
            let page_futures: Vec<_> = response
                .results
                .iter()
                .map(|page| {
                    import_page(
                        &client,
                        page,
                        name_prop_id,
                        page_prop_id,
                        &prop_map,
                        docs,
                        dbs,
                        config.covers_dir.as_deref(),
                        &notion_to_pinkha,
                        &reimport,
                    )
                })
                .collect();
            let mut imported = stream::iter(page_futures).buffered(IMPORT_CONCURRENCY);

            while let Some(result) = imported.next().await {
                // Cancellation checkpoint: drop the in-flight futures,
                // purge everything this run created and bail. The
                // map already contains every materialised leaf
                // (top pages register themselves right after their
                // doc is created) so the rollback is complete.
                if crate::extractors::cancel::requested() {
                    drop(imported);
                    purge_partial_import(
                        docs,
                        dbs,
                        book_created.then_some(pinkha_book_id),
                        &reimport,
                    );
                    return Err(ExtractorError::Cancelled);
                }
                let page = result?;
                // The row this leaf already has, if any: entries point at
                // their leaf, and the leaf carries the Notion origin.
                let existing_entry = dbs
                    .load(pinkha_book_id)?
                    .entries
                    .iter()
                    .find(|e| e.leaf_id == Some(page.leaf_id) && e.deleted_at.is_none())
                    .map(|e| e.id);
                {
                    let uow = NoOpUnitOfWork::with_leaves_books(docs, dbs);
                    match (existing_entry, page.claim) {
                        // Skip: the row stays as the user left it.
                        (Some(_), Claim::Skipped(_)) => {}
                        (Some(entry_id), _) => {
                            book_use_cases::update_entry(
                                &uow,
                                pinkha_book_id,
                                entry_id,
                                page.values,
                            )?;
                        }
                        (None, _) if page.created_time.is_empty() => {
                            book_use_cases::add_entry_with_leaf(
                                &uow,
                                pinkha_book_id,
                                page.values,
                                page.leaf_id,
                            )?;
                        }
                        (None, _) => {
                            book_use_cases::add_entry_with_leaf_and_created_at(
                                &uow,
                                pinkha_book_id,
                                page.values,
                                page.leaf_id,
                                page.created_time.clone(),
                            )?;
                        }
                    }
                }
                // The book row contributes the page itself; nested
                // child_page blocks turn into additional pinkha leaves
                // counted here so the import summary stays truthful.
                total_leaves += 1 + page.child_leaf_count;
                total_entries += 1;
                total_blocks += page.block_count;
                total_skipped += page.skipped_count;
            }
            drop(imported);

            if !response.has_more {
                break;
            }
            cursor = response.next_cursor;
        }

        // Concurrency is over — unwrap the map for the read-only passes.
        let notion_to_pinkha = notion_to_pinkha
            .into_inner()
            .unwrap_or_else(|e| e.into_inner());

        // 7. Second pass: rewrite Notion page-link URLs to internal
        //    `pinkha://leaf/{uuid}` links now that we know every Notion page's
        //    Pinkha equivalent. Done at the very end because mentions can
        //    point to pages later in the same book — we need the full
        //    map before rewriting any leaf.
        for pinkha_leaf_id in notion_to_pinkha.values() {
            rewrite_notion_mentions_logged(
                docs,
                *pinkha_leaf_id,
                &notion_to_pinkha,
                config.covers_dir.as_deref(),
            )?;
        }

        // 8. Publish-date source auto-adoption: when the Notion schema
        //    carries a Date column whose name marks it as the publish
        //    date (e.g. "Publication"), adopt it so every imported row
        //    (and its backing leaf) sorts by its true date instead
        //    of the import timestamp. Best-effort — a failure here must
        //    not fail an otherwise complete import.
        {
            let uow = NoOpUnitOfWork::with_leaves_books(docs, dbs);
            if let Ok(db) = book_use_cases::get_book(&uow, pinkha_book_id)
                && let Some(prop_id) = mapper::detect_publish_source(&db.properties)
            {
                let _ = use_cases::set_published_at_source(&uow, pinkha_book_id, Some(prop_id));
            }
        }

        Ok(ImportResult {
            app: "Notion",
            book_id: Some(pinkha_book_id),
            leaves: total_leaves,
            entries: total_entries,
            blocks: total_blocks,
            skipped: total_skipped,
        })
    }
}

/// Rolls back a cancelled import: hard-deletes every leaf **this run
/// created** (top pages and nested child pages) and the book if this run
/// created it. Best-effort on purpose — a rollback must never surface an
/// error of its own.
///
/// Only what this run created (PRO-235). The id map also holds leaves that
/// existed before — refreshed or skipped on a re-import — and purging those
/// would destroy notes the user already had.
fn purge_partial_import(
    docs: &(dyn LeafRepository + Send + Sync),
    dbs: &(dyn BookRepository + Send + Sync),
    created_book: Option<Uuid>,
    reimport: &Reimport,
) {
    let uow = NoOpUnitOfWork::with_leaves_books(docs, dbs);
    for leaf_id in reimport.created_ids() {
        // Soft-delete first (purge only touches trashed rows), then purge —
        // a cancelled import should leave no trace, not fill the trash.
        let _ = use_cases::delete_leaf(&uow, leaf_id);
        let _ = use_cases::purge_leaf(&uow, leaf_id);
    }
    if let Some(book_id) = created_book {
        let _ = book_use_cases::delete_book(&uow, book_id);
        let _ = book_use_cases::purge_book(&uow, book_id);
    }
}

// ── Page import helper ────────────────────────────────────────────────────────

/// Everything `import_page` produced for one Notion page. The entry
/// values are returned (not inserted) so the caller can append book
/// rows sequentially, in order, outside the concurrent fetch window.
struct ImportedPage {
    leaf_id: Uuid,
    /// Whether the leaf was created, refreshed or left alone (PRO-235):
    /// decides whether the book row is added, updated or kept.
    claim: Claim,
    values: HashMap<Uuid, PropertyValue>,
    block_count: usize,
    skipped_count: usize,
    child_leaf_count: usize,
    /// RFC 3339 timestamp of the Notion page's creation. Threaded so the
    /// book entry the caller inserts carries the real Notion date
    /// rather than the import time on both `created_at` and the
    /// derived `published_at`. Empty when Notion returned no date.
    created_time: String,
}

/// Imports one Notion page: creates a Pinkha leaf, fetches its
/// blocks, and returns the book-entry values the caller inserts —
/// kept out of this function so the concurrent fetch window never races
/// the book blob's load-modify-write cycle.
#[allow(clippy::too_many_arguments)]
async fn import_page(
    client: &NotionClient,
    page: &schema::NotionPageResult,
    name_prop_id: Uuid,
    page_prop_id: Uuid,
    prop_map: &HashMap<String, Uuid>,
    docs: &(dyn LeafRepository + Send + Sync),
    dbs: &(dyn BookRepository + Send + Sync),
    covers_dir: Option<&str>,
    notion_to_pinkha: &Mutex<HashMap<String, Uuid>>,
    reimport: &Reimport,
) -> Result<ImportedPage, ExtractorError> {
    // Extract the page title from the "title" property type.
    let plain_title = page
        .properties
        .values()
        .find_map(|v| {
            if let NotionPagePropValue::Title { title } = v {
                Some(
                    title
                        .iter()
                        .map(|r| r.plain_text.as_str())
                        .collect::<String>(),
                )
            } else {
                None
            }
        })
        .unwrap_or_else(|| "Untitled".to_string());

    // Find or create the Pinkha leaf (PRO-235). A new one threads Notion's
    // `created_time` through so the imported doc keeps its real creation
    // date in the SQLite row's `created_at` column; `now()` otherwise.
    let uow = NoOpUnitOfWork::with_leaves_books(docs, dbs);
    let claim = claim_leaf(
        docs,
        reimport,
        &page.id,
        parse_inline(&plain_title),
        &page.created_time,
        None,
    )?;
    let leaf_id = claim.id();
    // Register the mapping immediately: if the user cancels while this
    // future is still in flight, the rollback walks the map — a leaf
    // created but not yet registered would leak.
    notion_to_pinkha
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(normalize_notion_id(&page.id), leaf_id);

    // Debug log : record the Notion-side timestamp + what we forwarded
    // so we can verify the createdAt round-trip after import.
    // Carries the page title verbatim — debug-only, see `diagnostics`.
    if diagnostics::enabled() {
        diagnostics::log(
            covers_dir,
            &format!(
                "[createdAt] page={} title={:?} notion_created_time={:?} leaf_id={} claim={:?}",
                page.id, plain_title, page.created_time, leaf_id, claim
            ),
        );
    }

    // New leaves are locked by `claim_leaf` (the user reads the extracted
    // content before editing it); a refreshed one keeps the user's choice.
    //
    // With Skip, an already-imported page keeps everything: no decoration,
    // no content fetch. Its book row is still built below, in case the row
    // itself went missing.
    let (block_count, skipped_count, child_leaf_count) = if claim.writes() {
        decorate_and_fill(
            client,
            page,
            leaf_id,
            &uow,
            docs,
            covers_dir,
            notion_to_pinkha,
            reimport,
        )
        .await?
    } else {
        (0, 0, 0)
    };

    // Build the book entry values.
    let mut values: HashMap<Uuid, PropertyValue> = HashMap::new();

    // Synthetic fields.
    values.insert(
        name_prop_id,
        PropertyValue::Title(vec![InlineText {
            content: plain_title,
            styles: vec![],
        }]),
    );
    values.insert(page_prop_id, PropertyValue::Text(leaf_id.to_string()));

    // Notion properties → Pinkha property values.
    for (notion_name, pinkha_id) in prop_map {
        if let Some(notion_val) = page.properties.get(notion_name)
            && let Some(pinkha_val) = map_property_value(notion_val)
        {
            values.insert(*pinkha_id, pinkha_val);
        }
    }

    Ok(ImportedPage {
        leaf_id,
        claim,
        values,
        block_count,
        skipped_count,
        child_leaf_count,
        created_time: page.created_time.clone(),
    })
}

/// Cover, icon and content of one database row's leaf — what a fresh or a
/// refreshed page receives from Notion. Returns the block counts.
#[allow(clippy::too_many_arguments)]
async fn decorate_and_fill(
    client: &NotionClient,
    page: &schema::NotionPageResult,
    leaf_id: Uuid,
    uow: &NoOpUnitOfWork<'_>,
    docs: &(dyn LeafRepository + Send + Sync),
    covers_dir: Option<&str>,
    notion_to_pinkha: &Mutex<HashMap<String, Uuid>>,
    reimport: &Reimport,
) -> Result<(usize, usize, usize), ExtractorError> {
    // Carry the Notion cover over to the new Pinkha leaf. When a covers
    // directory is provided, the image is downloaded and stored locally —
    // critical for Notion-hosted URLs which expire after ~1h. Otherwise we
    // fall back to storing the raw URL (the SwiftUI renderer resolves it
    // via AsyncImage but it'll break once the URL dies).
    if let Some(url) = page.cover.as_ref().and_then(|c| c.url()) {
        let stored = if let Some(dir) = covers_dir {
            download_cover(client, url, dir, leaf_id)
                .await
                .unwrap_or_else(|_| url.to_string())
        } else {
            url.to_string()
        };
        use_cases::update_leaf_cover(uow, leaf_id, Some(stored))?;
    }

    // Icons are independent of covers in Notion (a page can have both, one,
    // or neither). Emojis stay as-is (the renderer prints them directly);
    // URL-shaped icons get downloaded with a `_icon` suffix so they don't
    // collide with the cover file on disk.
    if let Some(icon) = page.icon.as_ref() {
        let stored = match icon {
            schema::NotionPageIcon::Emoji { emoji } => Some(emoji.clone()),
            schema::NotionPageIcon::External { external } => {
                Some(download_or_keep_icon(client, &external.url, covers_dir, leaf_id).await)
            }
            schema::NotionPageIcon::File { file } => {
                Some(download_or_keep_icon(client, &file.url, covers_dir, leaf_id).await)
            }
            schema::NotionPageIcon::Unknown => None,
        };
        if let Some(value) = stored {
            use_cases::update_leaf_icon(uow, leaf_id, Some(value))?;
        }
    }

    // Fetch and set all blocks on the leaf efficiently (bulk in-memory, one
    // save). Child_page blocks encountered along the way materialise as
    // nested pinkha leaves linked to this one via `parent_leaf_id`.
    fetch_and_add_blocks(
        client,
        &page.id,
        leaf_id,
        docs,
        notion_to_pinkha,
        covers_dir,
        reimport,
    )
    .await
}

/// Paginates through a page's block children, fetches nested children
/// recursively, and saves once.
///
/// Returns `(total_block_count, total_skipped_count, child_leaf_count)` where
/// the counts are recursive (all levels included). `child_leaf_count` is the
/// number of nested pinkha leaves materialised from `child_page` blocks
/// encountered anywhere in the tree.
async fn fetch_and_add_blocks(
    client: &NotionClient,
    page_id: &str,
    leaf_id: Uuid,
    docs: &(dyn LeafRepository + Send + Sync),
    notion_to_pinkha: &Mutex<HashMap<String, Uuid>>,
    covers_dir: Option<&str>,
    reimport: &Reimport,
) -> Result<(usize, usize, usize), ExtractorError> {
    let (root_blocks, skipped, child_leaves) = fetch_blocks_recursive(
        client,
        page_id,
        leaf_id,
        docs,
        notion_to_pinkha,
        covers_dir,
        reimport,
    )
    .await?;

    let count = count_blocks_recursive(&root_blocks);

    // Bulk in-memory update: load → set root blocks → save once.
    //
    // **Assigned, not extended.** A fresh leaf has no blocks, so the two
    // were the same — until a re-import updates a leaf that already holds
    // the previous content: extending would show every block twice.
    let mut doc = docs.load(leaf_id)?;
    doc.blocks = root_blocks;
    docs.save(&doc)?;

    Ok((count, skipped, child_leaves))
}

async fn fetch_table_rows(
    client: &NotionClient,
    table_id: &str,
) -> Result<Vec<Vec<Cell>>, ExtractorError> {
    let mut rows = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let page = client.get_page_blocks(table_id, cursor.as_deref()).await?;
        rows.extend(table_rows(&page.results));
        if !page.has_more {
            return Ok(rows);
        }
        cursor = page.next_cursor;
    }
}

/// Recursively fetches all blocks for a given parent ID (page or block).
///
/// `owning_leaf_id` is the pinkha leaf these blocks belong to — used as
/// `parent_leaf_id` for any nested `child_page` materialised along the way.
/// `notion_to_pinkha` is grown as new pages are materialised so the post-
/// import link-rewriting pass picks them up too.
///
/// Returns the fully-built `Block` tree, the total number of skipped
/// (unmappable) Notion blocks, and the number of pinkha child leaves
/// created — all recursive.
async fn fetch_blocks_recursive(
    client: &NotionClient,
    parent_id: &str,
    owning_leaf_id: Uuid,
    docs: &(dyn LeafRepository + Send + Sync),
    notion_to_pinkha: &Mutex<HashMap<String, Uuid>>,
    covers_dir: Option<&str>,
    reimport: &Reimport,
) -> Result<(Vec<crate::domain::leaf::Block>, usize, usize), ExtractorError> {
    use crate::domain::leaf::{Block, BlockContent};

    let mut root_blocks: Vec<Block> = Vec::new();
    let mut total_skipped: usize = 0;
    let mut child_leaves_created: usize = 0;
    let mut cursor: Option<String> = None;

    loop {
        let response = client.get_page_blocks(parent_id, cursor.as_deref()).await?;

        for notion_block in &response.results {
            // Trace every block type Notion hands us so we can prove whether
            // the early-match on "child_page" actually fires.
            log_block_type(covers_dir, parent_id, &notion_block.type_);
            // Child-page block — materialise a nested pinkha leaf and
            // emit a `Page { id }` block in the parent that references it.
            // The child page's own content is fetched immediately so
            // navigation works as soon as the import completes.
            if notion_block.type_ == "child_page" {
                let title = notion_block
                    .child_page
                    .as_ref()
                    .map(|cp| cp.title.clone())
                    .unwrap_or_default();
                let child_id = import_child_page(
                    client,
                    &notion_block.id,
                    &title,
                    Some(owning_leaf_id),
                    docs,
                    notion_to_pinkha,
                    covers_dir,
                    reimport,
                )
                .await?;
                child_leaves_created += 1;
                // The Leaf block sits where the Notion `child_page` appeared
                // in the parent's flow — keeps the visual position Notion
                // users expect (e.g. mid-page, not always at the end).
                root_blocks.push(Block {
                    id: uuid::Uuid::new_v4(),
                    content: BlockContent::Leaf { id: child_id },
                    children: Vec::new(),
                    color: None,
                    background_color: None,
                    text_direction: None,
                    list_start: None,
                    task_mark: None,
                });
                continue;
            }

            // A table's children are its rows, not blocks inside it.
            if notion_block.type_ == "table" {
                let rows = fetch_table_rows(client, &notion_block.id).await?;
                if let Some(table) = with_table_rows(notion_block, rows) {
                    root_blocks.push(Block::new(BlockContent::Table(table)));
                }
                continue;
            }

            match map_block(notion_block) {
                Some(content) => {
                    let children = if notion_block.has_children {
                        // Recurse into this block's children. Children inherit
                        // the same `owning_leaf_id` because they live inside the
                        // same pinkha leaf.
                        let (child_blocks, child_skipped, child_leaf_subcount) =
                            Box::pin(fetch_blocks_recursive(
                                client,
                                &notion_block.id,
                                owning_leaf_id,
                                docs,
                                notion_to_pinkha,
                                covers_dir,
                                reimport,
                            ))
                            .await?;
                        total_skipped += child_skipped;
                        child_leaves_created += child_leaf_subcount;
                        child_blocks
                    } else {
                        Vec::new()
                    };

                    root_blocks.push(Block {
                        id: uuid::Uuid::new_v4(),
                        content,
                        children,
                        color: map_block_color(notion_block),
                        background_color: None,
                        text_direction: None,
                        list_start: None,
                        task_mark: None,
                    });
                }
                None => {
                    total_skipped += 1;
                    // Even if the parent block itself is unmappable, its children
                    // are lost — consistent with skipping the whole subtree.
                }
            }
        }

        if !response.has_more {
            break;
        }
        cursor = response.next_cursor;
    }

    Ok((root_blocks, total_skipped, child_leaves_created))
}

/// Finds or creates the pinkha leaf for a Notion `child_page` (or a page
/// picked on its own) and fetches its block tree (which may itself contain
/// further nested pages). Returns the leaf id, ready to be embedded in the
/// parent via a [`BlockContent::Leaf`] block.
///
/// A page already imported goes through the user's policy (PRO-235): with
/// Skip, it is left as it is and its content is not fetched at all.
#[allow(clippy::too_many_arguments)]
async fn import_child_page(
    client: &NotionClient,
    notion_id: &str,
    title: &str,
    parent_leaf_id: Option<Uuid>,
    docs: &(dyn LeafRepository + Send + Sync),
    notion_to_pinkha: &Mutex<HashMap<String, Uuid>>,
    covers_dir: Option<&str>,
    reimport: &Reimport,
) -> Result<Uuid, ExtractorError> {
    // Claim the leaf up front so we have its id before fetching any nested
    // content (a grand-child page that mentions us should rewrite to a known
    // id). New leaves are locked: the user reads imported content first.
    let claim = claim_leaf(
        docs,
        reimport,
        notion_id,
        vec![InlineText {
            content: title.to_string(),
            styles: Vec::new(),
        }],
        "",
        parent_leaf_id,
    )?;
    let child_id = claim.id();
    notion_to_pinkha
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(normalize_notion_id(notion_id), child_id);
    if !claim.writes() {
        return Ok(child_id);
    }

    // Fetch the page metadata to recover the icon and cover, which the
    // `child_page` block payload doesn't carry. A failed fetch shouldn't
    // abort the whole import — we just skip the decoration in that case.
    let get_page_result = client.get_page(notion_id).await;
    let log_line = match &get_page_result {
        Ok(meta) => format!(
            "OK '{}' (id={}): icon={:?} cover={}\n",
            title,
            notion_id,
            meta.icon,
            meta.cover.is_some()
        ),
        Err(err) => format!("FAIL '{}' (id={}): {err:?}\n", title, notion_id),
    };
    // `log_line` embeds the page title — debug-only, see `diagnostics`.
    diagnostics::console(&format!("[notion import] {}", log_line.trim_end()));
    diagnostics::log(covers_dir, &log_line);
    if let Ok(meta) = get_page_result {
        // Cover: same download path as `import_page` so Notion-hosted
        // covers don't expire on us.
        if let Some(url) = meta.cover.as_ref().and_then(|c| c.url()) {
            let stored = if let Some(dir) = covers_dir {
                download_cover(client, url, dir, child_id)
                    .await
                    .unwrap_or_else(|_| url.to_string())
            } else {
                url.to_string()
            };
            let mut decorated = docs.load(child_id)?;
            decorated.cover = Some(stored);
            docs.save(&decorated)?;
        }
        // Icon: emoji is kept as-is, image icons are downloaded next to
        // the cover (suffixed `_icon`) when a covers_dir is provided.
        if let Some(icon) = meta.icon.as_ref() {
            let stored = match icon {
                schema::NotionPageIcon::Emoji { emoji } => Some(emoji.clone()),
                schema::NotionPageIcon::External { external } => {
                    Some(download_or_keep_icon(client, &external.url, covers_dir, child_id).await)
                }
                schema::NotionPageIcon::File { file } => {
                    Some(download_or_keep_icon(client, &file.url, covers_dir, child_id).await)
                }
                schema::NotionPageIcon::Unknown => None,
            };
            if let Some(value) = stored {
                let mut decorated = docs.load(child_id)?;
                decorated.icon = Some(value);
                docs.save(&decorated)?;
            }
        }
    }

    // Fetch the child's content. The recursion threads through the same
    // `notion_to_pinkha` map so deeper child_pages register too.
    let (child_blocks, _skipped, _grand_child_count) = Box::pin(fetch_blocks_recursive(
        client,
        notion_id,
        child_id,
        docs,
        notion_to_pinkha,
        covers_dir,
        reimport,
    ))
    .await?;

    let mut child = docs.load(child_id)?;
    child.blocks = child_blocks;
    docs.save(&child)?;

    Ok(child_id)
}

/// Diagnostic helper — appends one line per Notion block to a debug log
/// in the covers directory. Used to verify which block types Notion
/// actually returns (in particular whether `child_page` shows up at all
/// from `get_page_blocks`).
fn log_block_type(covers_dir: Option<&str>, parent_id: &str, block_type: &str) {
    diagnostics::console(&format!(
        "[notion blocks] parent={parent_id} type={block_type}"
    ));
    diagnostics::log(
        covers_dir,
        &format!("[blocks] parent={parent_id} type={block_type}"),
    );
}

/// Counts blocks at all levels of the tree (recursive).
fn count_blocks_recursive(blocks: &[crate::domain::leaf::Block]) -> usize {
    blocks
        .iter()
        .map(|b| 1 + count_blocks_recursive(&b.children))
        .sum()
}
