//! Pinkha's MCP server: Claude Desktop reads a Pinkha vault — the folder of
//! Markdown files that is Pinkha's library — over stdio (phase 4 of
//! `utilities/docs/PINKHA-CLOUD.md`, § 5).
//!
//! - [`config`]: the command line, and where the index lives (never in the
//!   vault);
//! - [`read_only`]: the filesystem port that refuses every write, so that
//!   read-only does not depend on which tools exist;
//! - [`library`]: one method per tool, over the use cases;
//! - [`server`]: the tools as MCP declares them, served by `rmcp`.

pub mod config;
pub mod library;
pub mod read_only;
pub mod server;
