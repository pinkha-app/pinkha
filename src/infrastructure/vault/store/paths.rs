//! Vault paths: relative, `/`-separated, `""` for the vault itself.

use unicode_normalization::UnicodeNormalization;

/// The Compost (§ 2.5): discarded items. It is Obsidian's own trash folder
/// (« Move to Obsidian trash »), shared: Pinkha mirrors the original path
/// there, and reads whatever layout Obsidian leaves.
pub const COMPOST_DIR: &str = ".trash";

/// Where each device leaves what it shows for the others: the Desk, the
/// sort choices, the settings. Visible, because iCloud says nothing of
/// hidden files.
pub const SYNC_DIR: &str = "_sync";
/// Pinkha's rebuildable caches (§ 2.6).
pub const CACHE_DIR: &str = ".pinkha";
/// A shelf's own data, inside its folder (§ 2.1).
pub const SHELF_FILE: &str = ".pinkha.yaml";
pub const LEAF_EXTENSION: &str = ".md";
pub const BASE_EXTENSION: &str = ".base";

pub fn join(dir: &str, name: &str) -> String {
    if name.is_empty() {
        dir.to_string()
    } else if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// The folder holding `path`; `""` at the root.
pub fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

pub fn file_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// `Pain.md` → `Pain`.
pub fn leaf_stem(name: &str) -> Option<&str> {
    name.strip_suffix(LEAF_EXTENSION).filter(|s| !s.is_empty())
}

/// `Recettes/Pain.md` → `Recettes/Pain`: the folder of a leaf's sub-pages (§ 2.2).
pub fn subpage_dir(leaf_path: &str) -> &str {
    leaf_path.strip_suffix(LEAF_EXTENSION).unwrap_or(leaf_path)
}

/// A name or a path as Pinkha holds it: composed (NFC). An iPhone lists file
/// names decomposed (NFD) — `é` as `e` and an accent — and a title is read
/// from a name. APFS opens either spelling, so composing is safe to send back.
pub fn composed(path: &str) -> String {
    path.nfc().collect()
}

/// How two names are compared for a collision (§ 3.4): NFC, then case folded.
pub fn name_key(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase()
}

/// True when `path` is `dir` or inside it.
pub fn is_within(path: &str, dir: &str) -> bool {
    dir.is_empty() || path == dir || path.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))
}

/// `path` moved from under `from` to under `to`.
pub fn rebase(path: &str, from: &str, to: &str) -> String {
    if path == from {
        return to.to_string();
    }
    match path.strip_prefix(from).filter(|_| !from.is_empty()) {
        Some(rest) => format!("{to}{rest}"),
        None => join(to, path),
    }
}

/// The compost path of a live path: the same path under `.trash/`.
pub fn in_compost(path: &str) -> String {
    join(COMPOST_DIR, path)
}

/// The original path of a composted one.
pub fn out_of_compost(path: &str) -> &str {
    path.strip_prefix(COMPOST_DIR)
        .map(|r| r.strip_prefix('/').unwrap_or(r))
        .unwrap_or(path)
}

pub fn is_in_compost(path: &str) -> bool {
    is_within(path, COMPOST_DIR)
}

/// Items of a live folder the store never reads (§ 2.7): anything hidden
/// (`.obsidian/`, `.pinkha/`, `.pinkha.yaml`…, and `.trash/`, the Compost, read apart), and
/// the attachments and the devices' files at the root.
pub fn is_ignored(dir: &str, name: &str) -> bool {
    name.starts_with('.')
        || (dir.is_empty()
            && (name == crate::infrastructure::vault::leaf_format::ASSETS_DIR || name == SYNC_DIR))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_compose() {
        assert_eq!(join("", "a.md"), "a.md");
        assert_eq!(join("A", "b.md"), "A/b.md");
        assert_eq!(join(".trash", ""), ".trash");
        assert_eq!(parent("A/B/c.md"), "A/B");
        assert_eq!(parent("c.md"), "");
        assert_eq!(file_name("A/c.md"), "c.md");
        assert_eq!(leaf_stem("Pain.md"), Some("Pain"));
        assert_eq!(leaf_stem(".md"), None);
        assert_eq!(subpage_dir("R/Pain.md"), "R/Pain");
        assert!(is_within("A/B", "A") && is_within("A", "A") && !is_within("AB", "A"));
        assert!(is_within("x", ""));
        assert_eq!(rebase("A/B/c.md", "A/B", "Z"), "Z/c.md");
        assert_eq!(rebase("A", "A", "Z"), "Z");
        assert_eq!(rebase("c.md", "", "Z"), "Z/c.md");
        assert_eq!(in_compost("R/P.md"), ".trash/R/P.md");
        assert_eq!(out_of_compost(".trash/R/P.md"), "R/P.md");
        assert_eq!(out_of_compost("R/P.md"), "R/P.md");
        assert!(is_in_compost(".trash/x") && !is_in_compost(".trashx"));
    }

    #[test]
    fn names_collide_after_nfc_and_case_folding() {
        assert_eq!(name_key("Été.md"), name_key("e\u{301}te\u{301}.MD"));
        assert_ne!(name_key("Note"), name_key("Note 2"));
    }

    #[test]
    fn hidden_items_and_attachments_are_ignored() {
        for hidden in [".obsidian", ".trash", ".trash", ".pinkha", ".pinkha.yaml"] {
            assert!(is_ignored("", hidden));
            assert!(is_ignored("Shelf", hidden));
        }
        assert!(is_ignored("", "_assets"));
        assert!(!is_ignored("Shelf", "_assets"));
        assert!(!is_ignored("", "Note.md"));
    }
}
