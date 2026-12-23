//! The MCP face of [`Library`]: tool names, input schemas, annotations,
//! served by `rmcp`, the official Rust SDK.
//!
//! `rmcp` owns the protocol — JSON-RPC framing on stdio, both protocol eras
//! (the stateless 2026-07-28 revision and the `initialize` handshake of the
//! earlier ones), version negotiation, `tools/list`, errors. This file only
//! declares the tools and hands each call to [`Library`] on a blocking
//! thread: the vault is read with blocking file I/O.

use std::sync::Arc;

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};
use rmcp::{ServerHandler, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::library::{
    BookList, BookRows, LeafList, LeafMarkdown, Library, SearchResults, ShelfList, ToolResult,
    Written,
};

const INSTRUCTIONS: &str = "\
Pinkha is a notes app whose library is a folder of Markdown files (a vault, \
also readable by Obsidian). A leaf is a note (one .md file), a shelf is a \
folder, a book is a folder of leaves with properties (a database). Start with \
search, recent_leaves or list_leaves; read a leaf's Markdown with read_leaf; \
read a book's rows with query_book. Ids are UUIDs taken from these listings.";

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SearchArgs {
    /// Words to look for in titles, text, book titles and shelf names.
    /// Accents, case and dashes are ignored.
    pub query: String,
    /// At most this many results per kind (default 50).
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListLeavesArgs {
    /// The shelf whose leaves to list; omit for the leaves at the vault's root.
    pub shelf_id: Option<String>,
    /// At most this many leaves (default 50).
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RecentArgs {
    /// How many leaves (default 10).
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LeafIdArgs {
    /// The leaf's id, from a listing or a search.
    pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct QueryBookArgs {
    /// The book's id, from list_books or search.
    pub book_id: String,
    /// One of the book's views (its filters and sort); omit for the first.
    pub view_id: Option<String>,
    /// At most this many rows (default 50).
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CreateLeafArgs {
    /// The new leaf's title, which is also its file name.
    pub title: String,
    /// The shelf to put it in; omit for the vault's root.
    pub shelf_id: Option<String>,
    /// Its body, in Markdown.
    pub markdown: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AppendArgs {
    /// The leaf's id.
    pub id: String,
    /// The Markdown to add at the end of the leaf.
    pub markdown: String,
    /// The fingerprint read_leaf gave. If the file changed since, nothing
    /// is written: read it again.
    pub fingerprint: String,
}

/// The server: the library, and the tools it exposes.
#[derive(Clone)]
pub struct PinkhaServer {
    library: Arc<Library>,
    tool_router: ToolRouter<Self>,
}

impl PinkhaServer {
    /// The read tools always; the write tools only when the library is
    /// writable — a read-only server does not even list them.
    pub fn new(library: Library) -> Self {
        let mut tool_router = Self::read_tools();
        if library.writable() {
            tool_router.merge(Self::write_tools());
        }
        Self {
            library: Arc::new(library),
            tool_router,
        }
    }

    /// The names of the tools this server lists.
    pub fn tool_names(&self) -> Vec<String> {
        self.tool_router
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect()
    }

    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Library) -> ToolResult<T> + Send + 'static,
    ) -> Result<Json<T>, String> {
        let library = self.library.clone();
        tokio::task::spawn_blocking(move || work(&library))
            .await
            .map_err(|e| format!("the tool stopped: {e}"))?
            .map(Json)
            .map_err(|e| e.0)
    }
}

#[tool_router(router = read_tools, vis = "pub")]
impl PinkhaServer {
    /// Searches the vault like Pinkha's search: leaf titles, leaf text (with
    /// a snippet), book titles and shelf names.
    #[tool(annotations(
        title = "Search the library",
        read_only_hint = true,
        open_world_hint = false
    ))]
    async fn search(
        &self,
        Parameters(args): Parameters<SearchArgs>,
    ) -> Result<Json<SearchResults>, String> {
        self.run(move |l| l.search(&args.query, args.limit)).await
    }

    /// Lists every shelf (folder) of the vault, with its parent shelf.
    #[tool(annotations(title = "List shelves", read_only_hint = true, open_world_hint = false))]
    async fn list_shelves(&self) -> Result<Json<ShelfList>, String> {
        self.run(|l| l.list_shelves()).await
    }

    /// Lists every book (a folder of leaves with properties, like a database).
    #[tool(annotations(title = "List books", read_only_hint = true, open_world_hint = false))]
    async fn list_books(&self) -> Result<Json<BookList>, String> {
        self.run(|l| l.list_books()).await
    }

    /// Lists the leaves (notes) of a shelf, or those at the vault's root.
    #[tool(annotations(title = "List leaves", read_only_hint = true, open_world_hint = false))]
    async fn list_leaves(
        &self,
        Parameters(args): Parameters<ListLeavesArgs>,
    ) -> Result<Json<LeafList>, String> {
        self.run(move |l| l.list_leaves(args.shelf_id.as_deref(), args.limit))
            .await
    }

    /// Lists the most recently changed leaves, newest first.
    #[tool(annotations(
        title = "Recent leaves",
        read_only_hint = true,
        open_world_hint = false
    ))]
    async fn recent_leaves(
        &self,
        Parameters(args): Parameters<RecentArgs>,
    ) -> Result<Json<LeafList>, String> {
        self.run(move |l| l.recent_leaves(args.limit)).await
    }

    /// Reads a leaf: its Markdown file exactly as it is on disk (YAML
    /// properties, then the text), with the fingerprint a write asks back.
    #[tool(annotations(title = "Read a leaf", read_only_hint = true, open_world_hint = false))]
    async fn read_leaf(
        &self,
        Parameters(args): Parameters<LeafIdArgs>,
    ) -> Result<Json<LeafMarkdown>, String> {
        self.run(move |l| l.read_leaf(&args.id)).await
    }

    /// Reads a book's rows through one of its views: each row's leaf and
    /// its values, keyed by column name.
    #[tool(annotations(title = "Query a book", read_only_hint = true, open_world_hint = false))]
    async fn query_book(
        &self,
        Parameters(args): Parameters<QueryBookArgs>,
    ) -> Result<Json<BookRows>, String> {
        self.run(move |l| l.query_book(&args.book_id, args.view_id.as_deref(), args.limit))
            .await
    }
}

#[tool_router(router = write_tools, vis = "pub")]
impl PinkhaServer {
    /// Creates a leaf (a new Markdown file) in a shelf or at the vault's
    /// root. Never overwrites or deletes anything.
    #[tool(annotations(
        title = "Create a leaf",
        read_only_hint = false,
        destructive_hint = false,
        idempotent_hint = false,
        open_world_hint = false
    ))]
    async fn create_leaf(
        &self,
        Parameters(args): Parameters<CreateLeafArgs>,
    ) -> Result<Json<Written>, String> {
        self.run(move |l| {
            l.create_leaf(
                &args.title,
                args.shelf_id.as_deref(),
                args.markdown.as_deref(),
            )
        })
        .await
    }

    /// Adds Markdown at the end of a leaf. Refused when the file changed
    /// since read_leaf gave its fingerprint.
    #[tool(annotations(
        title = "Append to a leaf",
        read_only_hint = false,
        destructive_hint = false,
        idempotent_hint = false,
        open_world_hint = false
    ))]
    async fn append_to_leaf(
        &self,
        Parameters(args): Parameters<AppendArgs>,
    ) -> Result<Json<Written>, String> {
        self.run(move |l| l.append_to_leaf(&args.id, &args.markdown, &args.fingerprint))
            .await
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for PinkhaServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("pinkha-mcp", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }
}
