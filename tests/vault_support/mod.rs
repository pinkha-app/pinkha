//! The sample vault (`utilities/docs/vault-samples/`) as tests see it: its
//! files, and the link table the vault store would build from them.

#![allow(dead_code)]

pub mod migration_library;
pub mod proptest_ci;
pub mod zones;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use pinkha::domain::verse::{PassageRun, PassageVerse, RunTone, VersePassage};
use pinkha::infrastructure::vault::dates::WallClockZone;
use pinkha::infrastructure::vault::leaf_format::{
    LinkTable, LinkTarget, ParseContext, ParsedLeaf, WriteContext, parse_leaf, pinkha_namespace,
};
use uuid::Uuid;

pub const VERSE_REFERENCE: &str = "bereshit/bereshit-1?v=1-3";

pub struct SampleFile {
    /// Relative to the vault, `/`-separated: `Recettes/Pain.md`.
    pub path: String,
    pub stem: String,
    pub text: String,
    pub id: Uuid,
}

pub struct SampleVault {
    pub files: Vec<SampleFile>,
    pub books: HashMap<Uuid, String>,
    pub passage: VersePassage,
}

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("utilities/docs/vault-samples")
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("sample folder")
        .map(|e| e.expect("entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            walk(&path, out);
        } else {
            out.push(path);
        }
    }
}

impl SampleVault {
    pub fn load() -> Self {
        let root = root();
        let mut paths = Vec::new();
        walk(&root, &mut paths);
        let mut files = Vec::new();
        let mut books = HashMap::new();
        for path in paths {
            let relative = path
                .strip_prefix(&root)
                .expect("inside the vault")
                .to_string_lossy()
                .replace('\\', "/");
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if relative.ends_with(".base") {
                books.insert(Uuid::new_v5(&pinkha_namespace(), relative.as_bytes()), name);
                continue;
            }
            if !relative.ends_with(".md") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("UTF-8 sample");
            let stem = name.trim_end_matches(".md").to_string();
            files.push(SampleFile {
                path: relative,
                stem,
                text,
                id: Uuid::nil(),
            });
        }
        let passage = sample_passage(&files);
        let mut vault = Self {
            files,
            books,
            passage,
        };
        // Ids as the index would hold them: read once, without links.
        let ids: Vec<Uuid> = (0..vault.files.len())
            .map(|i| {
                let file = &vault.files[i];
                let table = LinkTable::default();
                let zone = zones::PARIS;
                let ctx = ParseContext {
                    file_stem: &file.stem,
                    relative_path: &file.path,
                    zone: &zone,
                    links: &table,
                    shelf_id: None,
                    parent_leaf_id: None,
                };
                parse_leaf(&file.text, &ctx).expect("sample parses").leaf.id
            })
            .collect();
        for (file, id) in vault.files.iter_mut().zip(ids) {
            file.id = id;
        }
        vault
    }

    pub fn file(&self, path: &str) -> &SampleFile {
        self.files
            .iter()
            .find(|f| f.path == path)
            .unwrap_or_else(|| panic!("no sample {path}"))
    }

    /// The link table as seen from `path`: sub-pages are the files in the
    /// folder named after it.
    pub fn table_for(&self, path: &str) -> LinkTable {
        let subpage_folder = format!("{}/", path.trim_end_matches(".md"));
        let mut table = LinkTable::default();
        for file in &self.files {
            if file.path.starts_with(".trash/") {
                continue;
            }
            let same_name = self
                .files
                .iter()
                .filter(|f| f.stem.to_lowercase() == file.stem.to_lowercase())
                .count();
            let link_path = if same_name == 1 {
                file.stem.clone()
            } else {
                file.path.trim_end_matches(".md").to_string()
            };
            let parent = file.path.rsplit_once('/').map_or("", |(dir, _)| dir);
            table.leaves.insert(
                file.id,
                LinkTarget {
                    path: link_path,
                    title: file.stem.clone(),
                    is_subpage: format!("{parent}/") == subpage_folder,
                },
            );
        }
        table.books = self.books.clone();
        table
            .passages
            .insert(VERSE_REFERENCE.to_string(), self.passage.clone());
        table
    }

    pub fn parse(&self, path: &str, zone: &dyn WallClockZone) -> ParsedLeaf {
        let file = self.file(path);
        let table = self.table_for(path);
        let ctx = ParseContext {
            file_stem: &file.stem,
            relative_path: &file.path,
            zone,
            links: &table,
            shelf_id: None,
            parent_leaf_id: None,
        };
        parse_leaf(&file.text, &ctx).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    /// Writes a parsed sample back, with or without its source.
    pub fn write(&self, path: &str, parsed: &ParsedLeaf, keep_source: bool) -> String {
        let file = self.file(path);
        let table = self.table_for(path);
        let zone = zones::PARIS;
        let ctx = WriteContext {
            file_stem: &file.stem,
            zone: &zone,
            links: &table,
            block_refs: &parsed.block_refs,
            previous: keep_source.then_some(&parsed.source),
            deleted_at: parsed.deleted_at.as_deref(),
            row: None,
        };
        pinkha::infrastructure::vault::leaf_format::write_leaf(&parsed.leaf, &ctx)
    }
}

/// The cached passage behind the verse samples: the text they show.
fn sample_passage(files: &[SampleFile]) -> VersePassage {
    let hebrew = files
        .iter()
        .find_map(|f| {
            let start = f.text.find("(bereshit / ")? + "(bereshit / ".len();
            let end = start + f.text[start..].find(')')?;
            Some(f.text[start..end].to_string())
        })
        .unwrap_or_default();
    let italic = |text: &str| PassageRun::Text {
        text: text.to_string(),
        italic: true,
        strong: false,
        tone: RunTone::Plain,
    };
    VersePassage {
        book_title: "Bereshit".into(),
        book_french: Some("Genèse".into()),
        unit_number: 1,
        verses: vec![
            PassageVerse {
                n: 1,
                runs: vec![
                    italic("(texte du verset 1, tel que le cache le garde)"),
                    PassageRun::Text {
                        text: " ".into(),
                        italic: false,
                        strong: false,
                        tone: RunTone::Plain,
                    },
                    PassageRun::Hebrew {
                        transliteration: Some("bereshit".into()),
                        hebrew,
                    },
                    PassageRun::Gloss {
                        runs: vec![italic("a gloss, left to the cache")],
                    },
                ],
            },
            PassageVerse {
                n: 2,
                runs: vec![italic("(texte du verset 2)")],
            },
            PassageVerse {
                n: 3,
                runs: vec![italic("(texte du verset 3)")],
            },
        ],
        fingerprint: "sample".into(),
    }
}
