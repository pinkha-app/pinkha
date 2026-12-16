//! `pinkha-mcp <vault-folder> [--allow-writes] [--cache-dir <folder>]`
//!
//! Started by the MCP client (Claude Desktop) as a subprocess: messages on
//! stdin and stdout, logs on stderr only — anything else on stdout would
//! break the protocol. It exits when the client closes stdin.

use std::path::PathBuf;
use std::process::ExitCode;

use pinkha_mcp::config::{self, Invocation, USAGE};
use pinkha_mcp::library::Library;
use pinkha_mcp::server::PinkhaServer;
use rmcp::ServiceExt;
use rmcp::transport::stdio;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg_cache = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from);
    let config = match config::parse(&args, home.as_deref(), xdg_cache.as_deref()) {
        Ok(Invocation::Serve(config)) => config,
        Ok(Invocation::Help) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Ok(Invocation::Version) => {
            println!("pinkha-mcp {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("pinkha-mcp: {error}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    // Opening reads the whole vault the first time (the index is built);
    // later launches only catch up with what changed.
    let opened = tokio::task::spawn_blocking(move || {
        let library = Library::open(&config);
        (config, library)
    })
    .await;
    let (config, library) = match opened {
        Ok((config, Ok(library))) => (config, library),
        Ok((config, Err(error))) => {
            eprintln!(
                "pinkha-mcp: cannot open `{}`: {error}",
                config.vault.display()
            );
            return ExitCode::FAILURE;
        }
        Err(error) => {
            eprintln!("pinkha-mcp: {error}");
            return ExitCode::FAILURE;
        }
    };
    eprintln!(
        "pinkha-mcp {}: serving `{}` ({}), index in `{}`",
        env!("CARGO_PKG_VERSION"),
        config.vault.display(),
        if config.allow_writes {
            "read-write"
        } else {
            "read-only"
        },
        config.cache_dir.display()
    );
    let service = match PinkhaServer::new(library).serve(stdio()).await {
        Ok(service) => service,
        Err(error) => {
            eprintln!("pinkha-mcp: {error}");
            return ExitCode::FAILURE;
        }
    };
    match service.waiting().await {
        Ok(_) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("pinkha-mcp: {error}");
            ExitCode::FAILURE
        }
    }
}
