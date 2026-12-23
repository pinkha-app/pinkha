//! `pinkha-migrate`: the migration to a vault (PINKHA-CLOUD § 4), on a Mac,
//! for a dry run — the same use case the app runs.
//!
//! ```text
//! cargo run --bin pinkha-migrate -- <library.db> <empty-destination> \
//!     [--covers DIR] [--images DIR] [--work DIR] [--ids]
//! ```
//!
//! The library file is **copied** first into the work folder (default:
//! `<destination>.work/`), and only the copy is opened: the file given is
//! never written. Give it a snapshot (`pinkha-*.db`), which holds its whole
//! history in one file; a live `pinkha.db` may keep recent writes in its
//! `-wal`, which a copy would miss.
//!
//! The report prints counts, categories, ids and codes — never content.
//! `--ids` lists every mismatch and skipped item by id.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use pinkha::application::migration::{MigrationProgress, migrate_library_to_vault};
use pinkha::infrastructure::migration::{PictureFolders, SqliteClassicLibrary, VaultTarget};
use pinkha::infrastructure::sqlite_leaf_store::SqliteLeafStore;
use pinkha::infrastructure::vault::dates::LocalZone;
use pinkha::infrastructure::vault::store::{StdFileSystem, StoreZone, VaultFileSystem};

struct Args {
    library: PathBuf,
    destination: PathBuf,
    covers: Option<PathBuf>,
    images: Option<PathBuf>,
    work: Option<PathBuf>,
    ids: bool,
}

const USAGE: &str = "usage: pinkha-migrate <library.db> <empty-destination> \
[--covers DIR] [--images DIR] [--work DIR] [--ids]";

fn parse() -> Result<Args, String> {
    let mut positional = Vec::new();
    let mut covers = None;
    let mut images = None;
    let mut work = None;
    let mut ids = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| {
            args.next()
                .map(PathBuf::from)
                .ok_or_else(|| format!("{name} needs a folder"))
        };
        match arg.as_str() {
            "--covers" => covers = Some(value("--covers")?),
            "--images" => images = Some(value("--images")?),
            "--work" => work = Some(value("--work")?),
            "--ids" => ids = true,
            "-h" | "--help" => return Err(USAGE.to_string()),
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            other => positional.push(PathBuf::from(other)),
        }
    }
    let [library, destination] =
        <[PathBuf; 2]>::try_from(positional).map_err(|_| USAGE.to_string())?;
    Ok(Args {
        library,
        destination,
        covers,
        images,
        work,
        ids,
    })
}

fn work_dir(args: &Args) -> PathBuf {
    args.work.clone().unwrap_or_else(|| {
        let mut name = args
            .destination
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_default();
        name.push(".work");
        args.destination.with_file_name(name)
    })
}

fn run(args: &Args) -> Result<bool, String> {
    if !args.library.is_file() {
        return Err("the library file does not exist".to_string());
    }
    let work = work_dir(args);
    std::fs::create_dir_all(&work).map_err(|e| format!("work folder: {e}"))?;
    std::fs::create_dir_all(&args.destination).map_err(|e| format!("destination: {e}"))?;

    // Only a copy is ever opened: opening applies the schema migrations.
    let copy = work.join("library-copy.db");
    if copy.exists() {
        return Err(format!(
            "{} exists: give an empty --work folder",
            copy.display()
        ));
    }
    std::fs::copy(&args.library, &copy).map_err(|e| format!("copy: {e}"))?;
    let store = SqliteLeafStore::new(&copy.to_string_lossy()).map_err(|e| e.to_string())?;

    let library = SqliteClassicLibrary::new(&store, work.join("snapshots"));
    let pictures = PictureFolders {
        covers: args
            .covers
            .clone()
            .unwrap_or_else(|| work.join("no-covers")),
        images: args
            .images
            .clone()
            .unwrap_or_else(|| work.join("no-images")),
    };
    let fs: Arc<dyn VaultFileSystem> = Arc::new(StdFileSystem::new(&args.destination));
    let cache: Arc<dyn VaultFileSystem> = Arc::new(StdFileSystem::new(work.join("caches")));
    let target = VaultTarget::new(
        fs,
        work.join("index.sqlite").to_string_lossy(),
        Some(cache),
        Box::new(|| Box::new(LocalZone) as Box<dyn StoreZone>),
    );

    let started = std::time::Instant::now();
    let progress = |p: MigrationProgress| {
        if p.done == p.total || p.done.is_multiple_of(250) {
            eprintln!("  {:?} {}/{}", p.step, p.done, p.total);
        }
    };
    let report = migrate_library_to_vault(&library, &pictures, &target, &progress)
        .map_err(|e| pinkha::application::migration::error_kind(&e))?;
    println!("{}", report.render_text(args.ids));
    println!("took      {:.1} s", started.elapsed().as_secs_f64());
    println!("snapshot  {}", file_name(Path::new(&report.snapshot_path)));
    Ok(report.is_clean())
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn main() -> ExitCode {
    let args = match parse() {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(message) => {
            eprintln!("pinkha-migrate: {message}");
            ExitCode::from(2)
        }
    }
}
