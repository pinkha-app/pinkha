//! The command line: which vault, where its index lives, whether writes are
//! allowed.
//!
//! ```text
//! pinkha-mcp <vault-folder> [--allow-writes] [--cache-dir <folder>]
//! ```
//!
//! The index is a cache, rebuildable from the files (PINKHA-CLOUD § 2), so it
//! never lives in the vault: a vault synced by iCloud would carry it to every
//! device, and Obsidian would see it.

use std::path::{Path, PathBuf};

use pinkha::infrastructure::vault::store::Fingerprint;

pub const USAGE: &str = "\
usage: pinkha-mcp <vault-folder> [--allow-writes] [--cache-dir <folder>]

  <vault-folder>      a Pinkha vault: Pinkha's iCloud folder or an Obsidian vault
  --allow-writes      expose create_leaf and append_to_leaf (read-only otherwise)
  --cache-dir <dir>   where the index lives (default: the user's cache folder);
                      must be outside the vault";

/// What the server was started with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The vault folder, absolute and resolved.
    pub vault: PathBuf,
    /// This vault's own cache folder: its index and the verse passages.
    pub cache_dir: PathBuf,
    pub allow_writes: bool,
}

/// What the command line asked for instead of a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    Serve(Config),
    Help,
    Version,
}

impl Config {
    /// The index database, inside this vault's cache folder.
    pub fn index_path(&self) -> PathBuf {
        self.cache_dir.join("index.sqlite")
    }
}

/// Reads the arguments (without the program name). `home` and `xdg_cache`
/// are the environment's `HOME` and `XDG_CACHE_HOME`, passed in so tests do
/// not depend on the machine.
pub fn parse(
    args: &[String],
    home: Option<&Path>,
    xdg_cache: Option<&Path>,
) -> Result<Invocation, String> {
    let mut vault: Option<PathBuf> = None;
    let mut cache_root: Option<PathBuf> = None;
    let mut allow_writes = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Invocation::Help),
            "-V" | "--version" => return Ok(Invocation::Version),
            "--allow-writes" => allow_writes = true,
            "--cache-dir" => {
                let dir = rest
                    .next()
                    .ok_or_else(|| "--cache-dir needs a folder".to_string())?;
                cache_root = Some(PathBuf::from(dir));
            }
            flag if flag.starts_with('-') => return Err(format!("unknown option `{flag}`")),
            path if vault.is_none() => vault = Some(PathBuf::from(path)),
            extra => return Err(format!("unexpected argument `{extra}`")),
        }
    }
    let vault = vault.ok_or_else(|| "missing the vault folder".to_string())?;
    let vault = std::fs::canonicalize(&vault)
        .map_err(|e| format!("cannot open the vault `{}`: {e}", vault.display()))?;
    if !vault.is_dir() {
        return Err(format!("`{}` is not a folder", vault.display()));
    }
    let cache_root = match cache_root {
        Some(root) => absolute(&root)?,
        None => default_cache_root(home, xdg_cache)?,
    };
    let cache_dir = cache_root.join(vault_key(&vault));
    if resolved(&cache_dir).starts_with(&vault) {
        return Err(format!(
            "the cache folder `{}` is inside the vault: choose one outside it",
            cache_dir.display()
        ));
    }
    Ok(Invocation::Serve(Config {
        vault,
        cache_dir,
        allow_writes,
    }))
}

/// One cache folder per vault, named after its path: two vaults never share
/// an index, and the same vault finds its index again at the next launch.
fn vault_key(vault: &Path) -> String {
    let hash = Fingerprint::of(vault.to_string_lossy().as_bytes()).into_string();
    let name = vault
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let safe: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    format!("{safe}-{}", &hash[..16])
}

/// macOS: `~/Library/Caches/pinkha-mcp`; elsewhere `$XDG_CACHE_HOME` or
/// `~/.cache`, as the XDG base directory specification says.
fn default_cache_root(home: Option<&Path>, xdg_cache: Option<&Path>) -> Result<PathBuf, String> {
    if cfg!(target_os = "macos") {
        let home = home.ok_or_else(|| "HOME is not set: pass --cache-dir".to_string())?;
        return Ok(home.join("Library/Caches/pinkha-mcp"));
    }
    if let Some(xdg) = xdg_cache.filter(|p| p.is_absolute()) {
        return Ok(xdg.join("pinkha-mcp"));
    }
    let home = home.ok_or_else(|| "HOME is not set: pass --cache-dir".to_string())?;
    Ok(home.join(".cache/pinkha-mcp"))
}

fn absolute(path: &Path) -> Result<PathBuf, String> {
    std::path::absolute(path).map_err(|e| format!("cannot resolve `{}`: {e}", path.display()))
}

/// `path` with its longest existing ancestor resolved (symlinks, `..`), so
/// that a cache folder not created yet still compares with the vault.
fn resolved(path: &Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut current = path.to_path_buf();
    loop {
        if let Ok(real) = std::fs::canonicalize(&current) {
            return missing.iter().rev().fold(real, |acc, part| acc.join(part));
        }
        match (current.file_name(), current.parent()) {
            (Some(name), Some(parent)) => {
                missing.push(name.to_os_string());
                current = parent.to_path_buf();
            }
            _ => return path.to_path_buf(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir =
                std::env::temp_dir().join(format!("pinkha-mcp-config-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).expect("temp dir");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn serve(invocation: Invocation) -> Config {
        match invocation {
            Invocation::Serve(config) => config,
            other => panic!("expected a server, got {other:?}"),
        }
    }

    #[test]
    fn a_vault_alone_is_read_only_with_its_index_in_the_user_cache() {
        let vault = TempDir::new();
        let home = TempDir::new();
        let config =
            serve(parse(&args(&[&vault.0.to_string_lossy()]), Some(&home.0), None).expect("parse"));
        assert!(!config.allow_writes);
        assert_eq!(config.vault, std::fs::canonicalize(&vault.0).expect("real"));
        assert!(config.cache_dir.starts_with(&home.0));
        assert!(config.index_path().ends_with("index.sqlite"));
        assert!(!config.cache_dir.starts_with(&config.vault));
    }

    #[test]
    fn writes_and_cache_dir_are_flags() {
        let vault = TempDir::new();
        let cache = TempDir::new();
        let config = serve(
            parse(
                &args(&[
                    "--allow-writes",
                    &vault.0.to_string_lossy(),
                    "--cache-dir",
                    &cache.0.to_string_lossy(),
                ]),
                None,
                None,
            )
            .expect("parse"),
        );
        assert!(config.allow_writes);
        assert!(config.cache_dir.starts_with(&cache.0));
    }

    #[test]
    fn two_vaults_get_two_cache_folders() {
        let one = TempDir::new();
        let two = TempDir::new();
        let cache = TempDir::new();
        let open = |vault: &TempDir| {
            serve(
                parse(
                    &args(&[
                        &vault.0.to_string_lossy(),
                        "--cache-dir",
                        &cache.0.to_string_lossy(),
                    ]),
                    None,
                    None,
                )
                .expect("parse"),
            )
            .cache_dir
        };
        assert_ne!(open(&one), open(&two));
        assert_eq!(open(&one), open(&one));
    }

    #[test]
    fn a_cache_inside_the_vault_is_refused() {
        let vault = TempDir::new();
        let inside = vault.0.join(".cache");
        let error = parse(
            &args(&[
                &vault.0.to_string_lossy(),
                "--cache-dir",
                &inside.to_string_lossy(),
            ]),
            None,
            None,
        )
        .expect_err("inside the vault");
        assert!(error.contains("inside the vault"), "{error}");
    }

    #[test]
    fn mistakes_are_named() {
        let vault = TempDir::new();
        let path = vault.0.to_string_lossy().to_string();
        assert!(
            parse(&[], None, None)
                .expect_err("no vault")
                .contains("missing")
        );
        assert!(
            parse(&args(&["--nope", &path]), None, None)
                .expect_err("flag")
                .contains("--nope")
        );
        assert!(
            parse(&args(&[&path, "extra"]), None, None)
                .expect_err("extra")
                .contains("extra")
        );
        assert!(
            parse(&args(&[&path, "--cache-dir"]), None, None)
                .expect_err("value")
                .contains("--cache-dir")
        );
        assert!(
            parse(&args(&["/no/such/vault/anywhere"]), None, None)
                .expect_err("missing folder")
                .contains("cannot open")
        );
        let file = vault.0.join("note.md");
        std::fs::write(&file, "x").expect("file");
        assert!(
            parse(&args(&[&file.to_string_lossy()]), None, None)
                .expect_err("a file")
                .contains("not a folder")
        );
    }

    #[test]
    fn help_and_version_win() {
        assert_eq!(parse(&args(&["--help"]), None, None), Ok(Invocation::Help));
        assert_eq!(parse(&args(&["-V"]), None, None), Ok(Invocation::Version));
    }

    #[test]
    fn the_default_cache_follows_the_platform() {
        let home = Path::new("/home/someone");
        let root = default_cache_root(Some(home), Some(Path::new("/xdg"))).expect("root");
        if cfg!(target_os = "macos") {
            assert_eq!(root, home.join("Library/Caches/pinkha-mcp"));
        } else {
            assert_eq!(root, Path::new("/xdg/pinkha-mcp"));
            assert_eq!(
                default_cache_root(Some(home), None).expect("root"),
                home.join(".cache/pinkha-mcp")
            );
        }
        assert!(default_cache_root(None, None).is_err());
    }
}
