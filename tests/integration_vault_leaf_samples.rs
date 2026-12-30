//! Every file of the sample vault (`utilities/docs/vault-samples/`) against
//! the leaf codec (`VAULT-FORMAT.md` §§ 1.2, 13).

mod vault_support;

use pinkha::domain::leaf::{BlockContent, ImageWidth, InlineStyle};
use pinkha::infrastructure::vault::leaf_format::provisional_leaf_id;
use vault_support::{SampleVault, VERSE_REFERENCE};

use vault_support::zones::PARIS;

/// The files in the syntax the spec recommends — the writer's own output.
const CANONICAL: [&str; 14] = [
    "Tous les blocs.md",
    "Tous les blocs/Une sous-page.md",
    "Références de blocs.md",
    "Couleurs — option B.md",
    "Souligné — option A.md",
    "Encadrés — option A.md",
    "Versets — option B.md",
    "Embeds — option A.md",
    "Images — option A.md",
    "Titre — option C.md",
    "Titre - option C, cas rare.md",
    "Enfants — option A.md",
    "Recettes/Pain.md",
    "Recettes/Pain/Levain.md",
];

#[test]
fn every_sample_reads_and_is_written_back_byte_for_byte() {
    let vault = SampleVault::load();
    assert!(vault.files.len() >= 30, "the whole sample vault is read");
    for file in &vault.files {
        let parsed = vault.parse(&file.path, &PARIS);
        let again = vault.write(&file.path, &parsed, true);
        assert_eq!(
            again, file.text,
            "{} changed on a write without edits",
            file.path
        );
    }
}

#[test]
fn recommended_samples_are_exactly_what_the_writer_writes() {
    let vault = SampleVault::load();
    for path in CANONICAL {
        let parsed = vault.parse(path, &PARIS);
        let fresh = vault.write(path, &parsed, false);
        assert_eq!(
            fresh,
            vault.file(path).text,
            "{path} is not in canonical form"
        );
    }
}

#[test]
fn an_edit_in_the_frontmatter_leaves_every_block_byte_for_byte() {
    let vault = SampleVault::load();
    for file in &vault.files {
        let mut parsed = vault.parse(&file.path, &PARIS);
        parsed.leaf.locked = !parsed.leaf.locked;
        let written = vault.write(&file.path, &parsed, true);
        let body = |text: &str| {
            text.strip_prefix("---\n")
                .and_then(|rest| rest.find("\n---\n").map(|end| rest[end + 5..].to_string()))
                .unwrap_or_else(|| text.to_string())
        };
        assert_eq!(body(&written), body(&file.text), "{}", file.path);
        assert!(
            written.contains("pinkha_locked: true") || file.text.contains("pinkha_locked: true")
        );
    }
}

#[test]
fn the_note_written_by_obsidian_gets_no_id_on_read() {
    let vault = SampleVault::load();
    let path = "Note écrite par Obsidian.md";
    let parsed = vault.parse(path, &PARIS);
    assert!(!parsed.has_stored_id);
    assert_eq!(parsed.leaf.id, provisional_leaf_id(path));
    assert_eq!(vault.write(path, &parsed, true), vault.file(path).text);
    assert!(!vault.write(path, &parsed, true).contains("\nid:"));

    let blocks = &parsed.leaf.blocks;
    assert!(
        blocks
            .iter()
            .any(|b| matches!(&b.content, BlockContent::Text(runs)
                if runs.iter().any(|run| run.styles == [InlineStyle::Comment])))
    );
    assert!(blocks.iter().any(|b| b.task_state() == Some('/')));
    assert!(
        !blocks
            .iter()
            .any(|b| matches!(&b.content, BlockContent::Raw { .. }))
    );
    let first = &parsed.leaf.blocks[0];
    let BlockContent::Text(runs) = &first.content else {
        panic!("a paragraph first");
    };
    let styled = |style: InlineStyle| -> Vec<&str> {
        runs.iter()
            .filter(|r| r.styles.contains(&style))
            .map(|r| r.content.as_str())
            .collect()
    };
    assert_eq!(styled(InlineStyle::Code), ["id", "id"]);
    assert!(styled(InlineStyle::Raw).is_empty(), "a tag is text");

    // The first write Pinkha makes there brings the id, at the top; a new
    // Pinkha key goes after the Pinkha keys that precede it; the user's
    // properties and every block stay as they were.
    let mut edited = parsed.clone();
    edited.leaf.locked = true;
    let written = vault.write(path, &edited, true);
    let expected = vault.file(path).text.replacen(
        "---\ntags:",
        &format!("---\nid: {}\npinkha_locked: true\ntags:", parsed.leaf.id),
        1,
    );
    assert_eq!(written, expected);
}

#[test]
fn all_the_blocks_sample_reads_as_every_block_pinkha_has() {
    let vault = SampleVault::load();
    let parsed = vault.parse("Tous les blocs.md", &PARIS);
    let leaf = &parsed.leaf;
    assert_eq!(leaf.title[0].content, "Tous les blocs");
    assert_eq!(leaf.icon.as_deref(), Some("🧪"));
    assert_eq!(
        leaf.cover.as_deref(),
        Some("3202ea4c-9e30-4214-853c-7f78d363559a.png")
    );
    assert_eq!(
        leaf.created_at.as_deref(),
        Some("2026-12-16T09:30:00+01:00")
    );
    assert_eq!(leaf.published_at, "2026-12-01T08:00:00+01:00");
    assert_eq!(leaf.manual_order, Some(1));
    let reader = leaf.reader_settings.as_ref().expect("reader settings");
    assert_eq!(reader.font_scale, 1.1);
    assert_eq!(reader.font_family.as_deref(), Some("Iowan Old Style"));
    assert!(reader.justify);

    let kinds: Vec<&str> = leaf
        .blocks
        .iter()
        .map(|b| match &b.content {
            BlockContent::Text(_) => "text",
            BlockContent::Heading { .. } => "heading",
            BlockContent::Quote { icon: Some(_), .. } => "callout",
            BlockContent::Quote { .. } => "quote",
            BlockContent::Divider => "divider",
            BlockContent::Todo { .. } => "todo",
            BlockContent::Breadcrumb => "breadcrumb",
            BlockContent::Book { .. } => "book",
            BlockContent::BulletedListItem(_) => "bullet",
            BlockContent::NumberedListItem(_) => "numbered",
            BlockContent::Code { .. } => "code",
            BlockContent::Leaf { .. } => "leaf",
            BlockContent::Embed { .. } => "embed",
            BlockContent::Image { .. } => "image",
            BlockContent::Verse { .. } => "verse",
            BlockContent::Callout { .. } => "callout",
            BlockContent::Table(_) => "table",
            BlockContent::Footnote { .. } => "footnote",
            BlockContent::Math { .. } => "math",
            BlockContent::Comment { .. } => "comment",
            BlockContent::Pdf { .. } => "pdf",
            BlockContent::Video { .. } => "video",
            BlockContent::Raw { .. } => "raw",
        })
        .collect();
    for kind in [
        "breadcrumb",
        "heading",
        "bullet",
        "numbered",
        "todo",
        "quote",
        "callout",
        "code",
        "divider",
        "table",
        "leaf",
        "embed",
        "image",
        "verse",
        "book",
    ] {
        assert!(kinds.contains(&kind), "no {kind} block in {kinds:?}");
    }
    assert!(!kinds.contains(&"raw"), "nothing raw in {kinds:?}");

    let mut references: Vec<&str> = parsed.block_refs.values().map(String::as_str).collect();
    references.sort_unstable();
    assert_eq!(references, vec!["callout1", "p4k9x2"]);

    let coloured = leaf
        .blocks
        .iter()
        .find(|b| b.color.is_some())
        .expect("a coloured block");
    assert_eq!(coloured.color.as_deref(), Some("red"));
    assert_eq!(coloured.background_color.as_deref(), Some("yellow"));

    let image = leaf
        .blocks
        .iter()
        .find_map(|b| match &b.content {
            BlockContent::Image { width, caption, .. } => Some((width, caption)),
            _ => None,
        })
        .expect("an image");
    assert_eq!(*image.0, ImageWidth::Small);
    assert!(image.1.iter().any(|r| r.styles == vec![InlineStyle::Bold]));

    let verse = leaf
        .blocks
        .iter()
        .find_map(|b| match &b.content {
            BlockContent::Verse { reference, passage } => Some((reference, passage)),
            _ => None,
        })
        .expect("a verse");
    assert_eq!(verse.0, VERSE_REFERENCE);
    assert_eq!(verse.1.as_ref(), Some(&vault.passage));

    let bullets_with_children = leaf
        .blocks
        .iter()
        .filter(|b| !b.children.is_empty())
        .count();
    assert_eq!(bullets_with_children, 2, "a bullet and a task have a child");
}

#[test]
fn the_rejected_options_still_read_without_loss() {
    let vault = SampleVault::load();
    let raw_count = |path: &str| {
        vault
            .parse(path, &PARIS)
            .leaf
            .blocks
            .iter()
            .filter(|b| matches!(b.content, BlockContent::Raw { .. }))
            .count()
    };
    // Written with a title, which Pinkha reads since.
    assert_eq!(raw_count("Encadrés — option B.md"), 0);
    assert_eq!(raw_count("Encadrés — option C.md"), 0);
    assert_eq!(raw_count("Images — option B.md"), 2);
    assert_eq!(raw_count("Images — option C.md"), 2);
    assert_eq!(raw_count("Enfants — option B.md"), 0, "indented, so code");
    // Option C of colours is read as colour, and written in option B's form.
    let parsed = vault.parse("Couleurs — option C.md", &PARIS);
    let fresh = vault.write("Couleurs — option C.md", &parsed, false);
    assert!(fresh.contains("<span style=\"color: var(--color-red)\">rouge</span>"));
}
