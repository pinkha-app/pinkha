//! The document itself: header, blocks, inline runs, verses.

use std::collections::BTreeSet;

use math_core::MathDisplay;
use publish_api::{AssetEntry, AssetKind, HtmlEntry, Manifest, is_page_id};
use uuid::Uuid;

use crate::domain::aside::for_a_reader;
use crate::domain::callout::{self, CalloutFold};
use crate::domain::diagram::is_diagram;
use crate::domain::highlight;
use crate::domain::leaf::{
    Block, BlockContent, ImageWidth, InlineStyle, InlineText, Leaf, footnote_labels,
    is_symbol_icon, is_web_address, same_footnote,
};
use crate::domain::place::{self, LeafLink, leaf_links};
use crate::domain::table::{Cell, ColumnAlignment, Table};
use crate::domain::task;
use crate::domain::text_colour;
use crate::domain::verse::{ONT_ATTRIBUTION, PassageRun, RunTone, VersePassage, VerseReference};
use crate::domain::{pdf, video};

use super::assets::{AssetCollector, sha256_hex, sniff};
use super::html::{attr, push_text, push_text_with_breaks, text};
use super::math::formula;
use super::palette::{PAPER, Theme};
use super::sanitize::{Flow, is_safe_href, sanitize};
use super::style::stylesheet;
use super::{Language, Medium, PageContext, RenderError, RenderedPage};

/// The words the page writes by itself.
struct Strings {
    untitled: &'static str,
    book: &'static str,
    verse_unavailable: &'static str,
    verse_invalid: &'static str,
    read_on_ont: &'static str,
    done: &'static str,
    not_done: &'static str,
    in_progress: &'static str,
    cancelled: &'static str,
    table: &'static str,
    formula: &'static str,
    diagram: &'static str,
    video: &'static str,
    source: &'static str,
    gloss: &'static str,
    published_with: &'static str,
}

const FRENCH: Strings = Strings {
    untitled: "Sans titre",
    book: "Un livre (base de données) n’est pas publié sur le web.",
    verse_unavailable: "Le texte de ce passage n’est pas disponible.",
    verse_invalid: "Référence de verset illisible.",
    read_on_ont: "Lire sur ontbible.com",
    done: "Fait",
    not_done: "À faire",
    in_progress: "En cours",
    cancelled: "Annulé",
    table: "Tableau",
    formula: "Formule",
    diagram: "Diagramme",
    video: "Vidéo",
    source: "Source du diagramme",
    gloss: "Note du traducteur",
    published_with: "Publié avec Pinkha",
};

const ENGLISH: Strings = Strings {
    untitled: "Untitled",
    book: "A book (database) is not published on the web.",
    verse_unavailable: "The text of this passage is not available.",
    verse_invalid: "Unreadable verse reference.",
    read_on_ont: "Read on ontbible.com",
    done: "Done",
    not_done: "To do",
    in_progress: "In progress",
    cancelled: "Cancelled",
    table: "Table",
    formula: "Formula",
    diagram: "Diagram",
    video: "Video",
    source: "Source of the diagram",
    gloss: "Translator’s note",
    published_with: "Published with Pinkha",
};

/// Of the words of a diagram, read aloud in its place.
const LONGEST_ALT: usize = 500;

/// Stands for a formula while the text around it is sanitised: a character
/// Unicode keeps out of every text.
const FORMULA_PLACE: char = '\u{FDD0}';

/// Puts the formulas in their places. One that source HTML drew into a tag
/// shows nowhere.
fn with_formulas(html: &str, formulas: Vec<String>) -> String {
    let mut formulas = formulas.into_iter();
    let mut is_in_tag = false;
    let mut out = String::with_capacity(html.len());
    for c in html.chars() {
        match c {
            FORMULA_PLACE => {
                let formula = formulas.next().unwrap_or_default();
                if !is_in_tag {
                    out.push_str(&formula);
                }
                continue;
            }
            '<' => is_in_tag = true,
            '>' => is_in_tag = false,
            _ => {}
        }
        out.push(c);
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Bulleted,
    Numbered,
    Todo,
}

fn list_kind(content: &BlockContent) -> Option<ListKind> {
    match content {
        BlockContent::BulletedListItem(_) => Some(ListKind::Bulleted),
        BlockContent::NumberedListItem(_) => Some(ListKind::Numbered),
        BlockContent::Todo { .. } => Some(ListKind::Todo),
        _ => None,
    }
}

/// A file the app keeps next to the vault (`<uuid>.png`), not a URL, an SF
/// Symbol or a built-in cover preset.
fn is_local_file(value: &str) -> bool {
    if value.contains("://")
        || is_symbol_icon(value)
        || value.starts_with("cover.")
        || value.chars().any(char::is_whitespace)
    {
        return false;
    }
    value.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.is_empty()
            && (1..=5).contains(&extension.len())
            && extension.chars().all(|c| c.is_ascii_alphanumeric())
    })
}

pub(super) fn plain_text(runs: &[InlineText]) -> String {
    runs.iter().map(|r| r.content.as_str()).collect()
}

fn direction(value: Option<&str>) -> Option<&'static str> {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("ltr") => Some("ltr"),
        Some("rtl") => Some("rtl"),
        _ => None,
    }
}

struct Renderer<'a, 'c> {
    context: &'a PageContext<'c>,
    strings: &'static Strings,
    assets: AssetCollector<'a>,
    /// The leaf's own direction: when set, blocks inherit it from `<main>`;
    /// when not, each text block guesses its own (`dir="auto"`), as the app's
    /// natural alignment does.
    leaf_direction: Option<&'static str>,
    theme: Theme,
    /// The footnotes' labels, in the order the page numbers them.
    note_order: Vec<String>,
    places: Places<'a>,
    notes: Vec<Note>,
}

pub(super) fn render(leaf: &Leaf, context: &PageContext<'_>) -> Result<RenderedPage, RenderError> {
    if !is_page_id(context.page_id) {
        return Err(RenderError::InvalidPageId {
            page_id: context.page_id.to_string(),
        });
    }
    let strings = match context.language {
        Language::French => &FRENCH,
        Language::English => &ENGLISH,
    };
    let leaf = &for_a_reader(leaf);
    let mut renderer = Renderer {
        context,
        strings,
        assets: AssetCollector::new(context.images, context.page_id, context.medium),
        leaf_direction: direction(leaf.text_direction.as_deref()),
        theme: Theme::from_name(leaf.theme.as_deref()),
        note_order: footnote_labels(&leaf.blocks),
        notes: Vec::new(),
        places: Places::of(leaf),
    };
    let mut main = String::new();
    renderer.header(leaf, &mut main)?;
    renderer.blocks(&leaf.blocks, &mut main)?;
    main.push_str(&renderer.footnotes());
    let html = renderer.document(leaf, renderer.theme, &main);
    let assets = renderer.assets.finish();
    let manifest = Manifest {
        html: HtmlEntry {
            sha256: sha256_hex(html.as_bytes()),
            size: html.len() as u64,
        },
        assets: assets
            .iter()
            .map(|asset| AssetEntry {
                name: asset.name.clone(),
                sha256: asset.sha256.clone(),
                size: asset.bytes.len() as u64,
            })
            .collect(),
    };
    if context.medium == Medium::Web {
        manifest
            .validate(&context.limits)
            .map_err(RenderError::TooLarge)?;
    }
    Ok(RenderedPage {
        html,
        assets,
        manifest,
    })
}

impl Renderer<'_, '_> {
    fn is_on_paper(&self) -> bool {
        self.context.medium == Medium::Paper
    }

    /// Never scrolled to, a picture that waits to be seen is not printed.
    fn picture_loading(&self) -> &'static str {
        if self.is_on_paper() {
            "decoding=\"sync\""
        } else {
            "loading=\"lazy\" decoding=\"async\""
        }
    }

    fn document(&self, leaf: &Leaf, theme: Theme, main: &str) -> String {
        let title = plain_text(&leaf.title);
        let title = if title.trim().is_empty() {
            self.strings.untitled.to_string()
        } else {
            title.trim().to_string()
        };
        let site = self
            .context
            .site_title
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let tab_title = match site {
            Some(site) => format!("{title} — {site}"),
            None => title,
        };
        let footer = match site {
            _ if self.is_on_paper() => String::new(),
            Some(site) => format!(
                "<footer><p>{} · {}</p></footer>\n",
                text(site),
                self.strings.published_with
            ),
            None => format!("<footer><p>{}</p></footer>\n", self.strings.published_with),
        };
        let main_dir = self
            .leaf_direction
            .map(|d| format!(" dir=\"{d}\""))
            .unwrap_or_default();
        format!(
            "<!doctype html>\n<html lang=\"{lang}\">\n<head>\n<meta charset=\"utf-8\">\n\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
<meta name=\"color-scheme\" content=\"dark light\">\n\
<meta name=\"robots\" content=\"noindex\">\n\
<meta name=\"generator\" content=\"Pinkha\">\n\
<title>{tab_title}</title>\n<style>{css}</style>\n</head>\n<body>\n\
<main{main_dir}>\n{main}</main>\n{footer}</body>\n</html>\n",
            lang = self.context.language.tag(),
            tab_title = text(&tab_title),
            css = stylesheet(theme, leaf.reader_settings.as_ref(), self.context.medium),
        )
    }

    fn header(&mut self, leaf: &Leaf, out: &mut String) -> Result<(), RenderError> {
        out.push_str("<header>\n");
        if let Some(cover) = leaf.cover.as_deref().filter(|c| is_local_file(c)) {
            let src = self.assets.add(cover)?;
            out.push_str(&format!(
                "<img class=\"cover\" src=\"{}\" alt=\"\">\n",
                attr(&src)
            ));
        }
        // An SF Symbol has no web equivalent and is left out rather than
        // replaced by a glyph that would say something else.
        match leaf.icon.as_deref().map(str::trim) {
            Some(icon) if is_local_file(icon) => {
                let src = self.assets.add(icon)?;
                out.push_str(&format!(
                    "<div class=\"icon\"><img class=\"icon-image\" src=\"{}\" alt=\"\"></div>\n",
                    attr(&src)
                ));
            }
            Some(icon)
                if !icon.is_empty()
                    && !is_symbol_icon(icon)
                    && !icon.contains("://")
                    && !icon.starts_with("cover.")
                    && icon.chars().count() <= 16 =>
            {
                out.push_str(&format!(
                    "<div class=\"icon\" aria-hidden=\"true\">{}</div>\n",
                    text(icon)
                ));
            }
            _ => {}
        }
        let title = if plain_text(&leaf.title).trim().is_empty() {
            text(self.strings.untitled)
        } else {
            self.inline(&leaf.title)
        };
        let dir = if self.leaf_direction.is_none() {
            " dir=\"auto\""
        } else {
            ""
        };
        out.push_str(&format!(
            "<h1 class=\"title\"{dir}>{title}</h1>\n</header>\n"
        ));
        Ok(())
    }

    // ── Blocks ───────────────────────────────────────────────────────────────

    fn blocks(&mut self, blocks: &[Block], out: &mut String) -> Result<(), RenderError> {
        let mut i = 0;
        while i < blocks.len() {
            if let Some(kind) = list_kind(&blocks[i].content) {
                let end = (i + 1..blocks.len())
                    .find(|&k| {
                        list_kind(&blocks[k].content) != Some(kind)
                            || (kind == ListKind::Numbered && blocks[k].list_start.is_some())
                    })
                    .unwrap_or(blocks.len());
                self.list(kind, &blocks[i..end], out)?;
                i = end;
            } else {
                self.block(&blocks[i], out)?;
                i += 1;
            }
        }
        Ok(())
    }

    /// ` class="…" dir="…"` for a block: its colours, plus `extra` classes.
    fn attributes(&self, block: &Block, extra: &[&str], textual: bool) -> String {
        let mut classes: Vec<String> = extra.iter().map(|c| c.to_string()).collect();
        if let Some(name) = block.color.as_deref().and_then(text_colour::canonical) {
            classes.push(format!("c-{name}"));
        }
        if let Some(name) = block
            .background_color
            .as_deref()
            .and_then(text_colour::canonical)
        {
            classes.push(format!("bg-{name}"));
        }
        let mut out = String::new();
        if let Some(anchor) = self.places.anchor(block.id) {
            out.push_str(&format!(" id=\"{anchor}\""));
        }
        if !classes.is_empty() {
            out.push_str(&format!(" class=\"{}\"", classes.join(" ")));
        }
        if textual {
            match direction(block.text_direction.as_deref()) {
                Some(dir) => out.push_str(&format!(" dir=\"{dir}\"")),
                None if self.leaf_direction.is_none() => out.push_str(" dir=\"auto\""),
                None => {}
            }
        }
        out
    }

    fn list(
        &mut self,
        kind: ListKind,
        items: &[Block],
        out: &mut String,
    ) -> Result<(), RenderError> {
        let (open, close) = match kind {
            ListKind::Bulleted => ("<ul>".to_string(), "</ul>"),
            ListKind::Numbered => match items.first().and_then(|item| item.list_start) {
                Some(start) if start != 1 => (format!("<ol start=\"{start}\">"), "</ol>"),
                _ => ("<ol>".to_string(), "</ol>"),
            },
            ListKind::Todo => ("<ul class=\"todo\">".to_string(), "</ul>"),
        };
        out.push_str(&open);
        out.push('\n');
        for item in items {
            match &item.content {
                BlockContent::Todo { text: runs, done } => {
                    let mark = item.task_state().unwrap_or(task::OPEN);
                    let state = if *done { "done" } else { "open" };
                    out.push_str(&format!("<li{}>", self.attributes(item, &[state], true)));
                    let (shown, label) = match mark {
                        task::OPEN => (String::new(), self.strings.not_done.to_string()),
                        task::DONE => ("✓".into(), self.strings.done.to_string()),
                        task::IN_PROGRESS => ("/".into(), self.strings.in_progress.to_string()),
                        task::CANCELLED => ("–".into(), self.strings.cancelled.to_string()),
                        other => (text(&other.to_string()), other.to_string()),
                    };
                    out.push_str(&format!(
                        "<span class=\"box\" role=\"img\" aria-label=\"{}\">{shown}</span>\
<div class=\"todo-body\"><span class=\"todo-text\">{}</span>",
                        attr(&label),
                        self.inline(runs)
                    ));
                    if !item.children.is_empty() {
                        out.push('\n');
                        self.blocks(&item.children, out)?;
                    }
                    out.push_str("</div></li>\n");
                }
                BlockContent::BulletedListItem(runs) | BlockContent::NumberedListItem(runs) => {
                    out.push_str(&format!(
                        "<li{}>{}",
                        self.attributes(item, &[], true),
                        self.inline(runs)
                    ));
                    if !item.children.is_empty() {
                        out.push('\n');
                        self.blocks(&item.children, out)?;
                    }
                    out.push_str("</li>\n");
                }
                _ => {}
            }
        }
        out.push_str(close);
        out.push('\n');
        Ok(())
    }

    fn block(&mut self, block: &Block, out: &mut String) -> Result<(), RenderError> {
        match &block.content {
            BlockContent::Text(runs) => {
                let body = if plain_text(runs).is_empty() {
                    "<br>".to_string()
                } else {
                    self.inline(runs)
                };
                out.push_str(&format!(
                    "<p{}>{body}</p>\n",
                    self.attributes(block, &[], true)
                ));
            }
            BlockContent::Heading { text: runs, level } => {
                // The leaf's title is the page's h1. HTML stops at h6, so the
                // sixth level is an h6 told apart by its class.
                let tag = format!("h{}", (*level).clamp(1, 5) + 1);
                let class: &[&str] = if *level > 5 { &["level-6"] } else { &[] };
                out.push_str(&format!(
                    "<{tag}{}>{}</{tag}>\n",
                    self.attributes(block, class, true),
                    self.inline(runs)
                ));
            }
            // It folds without a script: `<details>`.
            BlockContent::Callout { kind, title, fold } => {
                let (colour, symbol) = callout::look(kind);
                let title = match self.inline(title) {
                    title if title.trim().is_empty() => text(&callout::default_title(kind)),
                    title => title,
                };
                let (outer, inner, open) = match fold {
                    CalloutFold::Fixed => ("div", "p", ""),
                    CalloutFold::Open => ("details", "summary", " open"),
                    CalloutFold::Closed => ("details", "summary", ""),
                };
                let mut inside = String::new();
                self.blocks(&block.children, &mut inside)?;
                out.push_str(&format!(
                    "<{outer}{}{open}>\n<{inner} class=\"panel-title\">\
<span aria-hidden=\"true\">{symbol}</span> {title}</{inner}>\n{inside}</{outer}>\n",
                    self.attributes(block, &["panel", &format!("panel-{colour}")], true)
                ));
                return Ok(());
            }
            // What a quote holds is inside it, not under it.
            BlockContent::Quote { icon, text: runs } => {
                let mut inside = self.inline(runs);
                if !block.children.is_empty() {
                    if !inside.is_empty() {
                        inside = format!("<p>{inside}</p>");
                    }
                    inside.push('\n');
                    self.blocks(&block.children, &mut inside)?;
                }
                match icon.as_deref().map(str::trim) {
                    Some(icon) => {
                        let icon_html = if icon.is_empty() || is_symbol_icon(icon) {
                            String::new()
                        } else {
                            format!(
                                "<span class=\"callout-icon\" aria-hidden=\"true\">{}</span>",
                                text(icon)
                            )
                        };
                        out.push_str(&format!(
                            "<div{}>{icon_html}<div class=\"callout-text\">{inside}</div></div>\n",
                            self.attributes(block, &["callout"], true)
                        ));
                    }
                    None => out.push_str(&format!(
                        "<blockquote{}>{inside}</blockquote>\n",
                        self.attributes(block, &[], true)
                    )),
                }
                return Ok(());
            }
            BlockContent::Divider => out.push_str("<hr>\n"),
            // Navigation inside the app: a page has no shelf to walk up to.
            BlockContent::Breadcrumb => {}
            BlockContent::Book { .. } => out.push_str(&format!(
                "<p{}>{}</p>\n",
                self.attributes(block, &["placeholder"], false),
                text(self.strings.book)
            )),
            BlockContent::Code {
                language,
                text: code,
            } => {
                if is_diagram(language) && self.diagram(block, code, out)? {
                    return self.children(block, out);
                }
                let language: String = language
                    .trim()
                    .to_ascii_lowercase()
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || "+#._-".contains(*c))
                    .take(32)
                    .collect();
                let class = if language.is_empty() {
                    String::new()
                } else {
                    format!(" class=\"language-{}\"", attr(&language))
                };
                out.push_str(&format!(
                    "<pre{} dir=\"ltr\"><code{class}>{}</code></pre>\n",
                    self.attributes(block, &[], false),
                    text(code)
                ));
            }
            BlockContent::Leaf { id } => self.subpage(
                block,
                &LeafLink {
                    leaf: Some(*id),
                    place: None,
                },
                out,
            ),
            BlockContent::Embed { url } => self.embed(block, url, out),
            // A page holds no viewer: the reader learns what is there.
            BlockContent::Pdf { file, .. } => out.push_str(&format!(
                "<p{}>PDF — {}</p>\n",
                self.attributes(block, &["placeholder"], true),
                text(pdf::title(file))
            )),
            BlockContent::Video { file, .. } => out.push_str(&format!(
                "<p{}>{} — {}</p>\n",
                self.attributes(block, &["placeholder"], true),
                self.strings.video,
                text(video::title(file))
            )),
            BlockContent::Image {
                file,
                caption,
                width,
            } => {
                // A page fetches nothing: a picture on the web is a link to it.
                if is_web_address(file) {
                    let alt = plain_text(caption);
                    let label = if alt.trim().is_empty() {
                        file
                    } else {
                        alt.trim()
                    };
                    self.web_picture(block, file, label, out);
                    return Ok(());
                }
                let src = self.assets.add(file)?;
                let (class, style) = match width {
                    ImageWidth::Small => ("w-small", String::new()),
                    ImageWidth::Medium => ("w-medium", String::new()),
                    ImageWidth::Full => ("w-full", String::new()),
                    ImageWidth::Pixels(pixels) => {
                        let share = f64::from(*pixels) / f64::from(ImageWidth::COLUMN_PIXELS);
                        ("w-free", format!(" style=\"width:{:.3}%\"", share * 100.0))
                    }
                };
                let alt = plain_text(caption);
                out.push_str(&format!(
                    "<figure{}><img{style} src=\"{}\" alt=\"{}\" {}>",
                    self.attributes(block, &["image", class], false),
                    attr(&src),
                    attr(alt.trim()),
                    self.picture_loading()
                ));
                if !alt.trim().is_empty() {
                    out.push_str(&format!(
                        "<figcaption dir=\"auto\">{}</figcaption>",
                        self.inline(caption)
                    ));
                }
                out.push_str("</figure>\n");
            }
            BlockContent::Verse { reference, passage } => {
                self.verse(block, reference, passage.as_ref(), out);
            }
            // Gathered at the end of the page, where their marks lead.
            BlockContent::Footnote { label, text: runs } => {
                let mut inside = self.inline(runs);
                if !block.children.is_empty() {
                    inside.push('\n');
                    self.blocks(&block.children, &mut inside)?;
                }
                let attributes = self.attributes(block, &[], true);
                self.notes.push(Note {
                    label: label.clone(),
                    html: format!(
                        "<li id=\"{}\"{attributes}>{inside}</li>\n",
                        note_anchor(self.number_of(label))
                    ),
                });
                return Ok(());
            }
            BlockContent::Table(table) => self.table(block, table, out),
            // Like a table, a long one scrolls in its own frame.
            BlockContent::Math { tex } => out.push_str(&format!(
                "<div{} role=\"region\" aria-label=\"{}\" tabindex=\"0\">{}</div>\n",
                self.attributes(block, &["formula"], false),
                attr(self.strings.formula),
                formula(tex, MathDisplay::Block)
            )),
            // Gone since `for_a_reader`, and never written if it were not.
            BlockContent::Comment { .. } => {}
            BlockContent::Raw { markdown } => out.push_str(&format!(
                "<div{}>{}</div>\n",
                self.attributes(block, &["raw"], true),
                sanitize(markdown, Flow::Block)
            )),
            BlockContent::Todo { .. }
            | BlockContent::BulletedListItem(_)
            | BlockContent::NumberedListItem(_) => {
                self.list(
                    list_kind(&block.content).unwrap_or(ListKind::Bulleted),
                    std::slice::from_ref(block),
                    out,
                )?;
                return Ok(());
            }
        }
        self.children(block, out)
    }

    fn children(&mut self, block: &Block, out: &mut String) -> Result<(), RenderError> {
        if !block.children.is_empty() {
            out.push_str("<div class=\"children\">\n");
            self.blocks(&block.children, out)?;
            out.push_str("</div>\n");
        }
        Ok(())
    }

    /// A diagram: its picture in the colours of each scheme, and its source
    /// under it. `false` when it could not be drawn, and nothing was written.
    fn diagram(
        &mut self,
        block: &Block,
        source: &str,
        out: &mut String,
    ) -> Result<bool, RenderError> {
        let schemes = match self.context.medium {
            Medium::Web => self.theme.schemes(),
            Medium::Paper => [PAPER; 2],
        };
        let mut pictures = Vec::new();
        for scheme in schemes {
            let drawn =
                self.context
                    .diagrams
                    .diagram(source, &scheme.page.css(), &scheme.text.css());
            let Some(picture) = drawn.filter(|it| sniff(&it.bytes) == Ok(AssetKind::Png)) else {
                return Ok(false);
            };
            pictures.push(picture);
        }
        let mut addresses = Vec::new();
        for picture in &pictures {
            addresses.push(
                self.assets
                    .add_bytes(self.strings.diagram, picture.bytes.clone())?,
            );
        }
        let words: String = pictures[0].words.chars().take(LONGEST_ALT).collect();
        let alt = if words.trim().is_empty() {
            self.strings.diagram.to_string()
        } else {
            format!("{}: {}", self.strings.diagram, words.trim())
        };
        // Down to three quarters of its size to fit the page, then it scrolls:
        // smaller, its words cannot be read.
        let (width, height) = (pictures[0].width, pictures[0].height);
        out.push_str(&format!(
            "<figure{}><div class=\"frame\" role=\"region\" aria-label=\"{}\" tabindex=\"0\"><picture>\
             <source media=\"(prefers-color-scheme: dark)\" srcset=\"{}\">\
             <img style=\"max-width:max(100%,{}px)\" src=\"{}\" alt=\"{}\" width=\"{width}\" height=\"{height}\" {}></picture></div>\
             <details><summary>{}</summary><pre dir=\"ltr\"><code class=\"language-mermaid\">{}</code></pre></details></figure>\n",
            self.attributes(block, &["diagram"], false),
            attr(self.strings.diagram),
            attr(&addresses[1]),
            width * 3 / 4,
            attr(&addresses[0]),
            attr(&alt),
            self.picture_loading(),
            text(self.strings.source),
            text(source)
        ));
        Ok(true)
    }

    /// A wide table scrolls inside its own frame, which takes the keyboard's
    /// focus so that it can be scrolled without a pointer.
    fn table(&self, block: &Block, table: &Table, out: &mut String) {
        out.push_str(&format!(
            "<div{} role=\"region\" aria-label=\"{}\" tabindex=\"0\"><table>\n",
            self.attributes(block, &["table"], true),
            attr(self.strings.table)
        ));
        let row = |cells: &[Cell], tag: &str, out: &mut String| {
            out.push_str("<tr>");
            for (cell, alignment) in cells.iter().zip(table.alignments()) {
                let class = match alignment {
                    ColumnAlignment::Natural => "",
                    ColumnAlignment::Left => " class=\"left\"",
                    ColumnAlignment::Center => " class=\"center\"",
                    ColumnAlignment::Right => " class=\"right\"",
                };
                out.push_str(&format!("<{tag}{class}>{}</{tag}>", self.inline(cell)));
            }
            out.push_str("</tr>\n");
        };
        // A blank header names nothing: a screen reader would announce it.
        if !table.has_blank_header() {
            out.push_str("<thead>");
            row(&table.rows()[0], "th", out);
            out.push_str("</thead>\n");
        }
        out.push_str("<tbody>\n");
        for cells in &table.rows()[1..] {
            row(cells, "td", out);
        }
        out.push_str("</tbody>\n</table></div>\n");
    }

    // ── Footnotes ────────────────────────────────────────────────────────────

    /// A note's number: its place among the marks of the page, whatever its
    /// label. A note no mark leads to comes after the others.
    fn number_of(&self, label: &str) -> usize {
        self.note_order
            .iter()
            .position(|known| same_footnote(known, label))
            .map_or(self.note_order.len() + 1, |index| index + 1)
    }

    fn footnotes(&mut self) -> String {
        if self.notes.is_empty() {
            return String::new();
        }
        let mut notes = std::mem::take(&mut self.notes);
        notes.sort_by_key(|note| self.number_of(&note.label));
        let items: String = notes.into_iter().map(|note| note.html).collect();
        format!("<section class=\"footnotes\">\n<hr>\n<ol>\n{items}</ol>\n</section>\n")
    }

    // ── Links between leaves ─────────────────────────────────────────────────

    /// The page of a published leaf: the URL the server gave it. One that is
    /// not an `https`/`http` URL ending in a valid page id is treated as
    /// unpublished: nothing unchecked is ever written in an href.
    fn published_href(&self, leaf: Uuid) -> Option<String> {
        self.context
            .leaves
            .page_url(leaf)
            .filter(|url| is_page_url(url))
    }

    /// A published sub-page is a link under its title. An unpublished one
    /// is **nothing** — no title, no placeholder: a title can be private
    /// (Gloire, 2026-12-16). Paper stays with the writer: it is there.
    fn subpage(&self, block: &Block, link: &LeafLink, out: &mut String) {
        let Some(id) = link.leaf else {
            return self.place_of_this_page(block, link, out);
        };
        let href = self.published_href(id);
        if href.is_none() && !self.is_on_paper() {
            return;
        }
        let title = self
            .context
            .leaves
            .title(id)
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
        let attributes = self.attributes(block, &["subpage"], true);
        let title = text(&link.title(title.as_deref().unwrap_or(self.strings.untitled)));
        out.push_str(&match href {
            Some(href) => format!(
                "<p{attributes}><a href=\"{}\" rel=\"noopener noreferrer\">{title}</a></p>\n",
                attr(&href)
            ),
            None => format!("<p{attributes}>{title}</p>\n"),
        });
    }

    /// A passage of this very page, shown again in the app: here, a link to it.
    fn place_of_this_page(&self, block: &Block, link: &LeafLink, out: &mut String) {
        let (Some(href), Some(words)) = (self.places.href(link), self.places.words(link)) else {
            return;
        };
        out.push_str(&format!(
            "<p{}><a href=\"{}\" rel=\"noopener noreferrer\">{}</a></p>\n",
            self.attributes(block, &["subpage"], true),
            attr(&href),
            text(&words)
        ));
    }

    fn web_picture(&self, block: &Block, url: &str, label: &str, out: &mut String) {
        let attributes = self.attributes(block, &["embed"], false);
        match external_href(url) {
            Some(href) => out.push_str(&format!(
                "<p{attributes}><a href=\"{}\" rel=\"noopener noreferrer\">{}</a></p>\n",
                attr(href),
                text(label)
            )),
            None => out.push_str(&format!("<p{attributes}>{}</p>\n", text(label))),
        }
    }

    fn embed(&self, block: &Block, url: &str, out: &mut String) {
        if let Some(link) = LeafLink::parse(url) {
            self.subpage(block, &link, out);
            return;
        }
        let attributes = self.attributes(block, &["embed"], false);
        match external_href(url) {
            Some(href) => out.push_str(&format!(
                "<p{attributes}><a href=\"{}\" rel=\"noopener noreferrer\">{}</a></p>\n",
                attr(href),
                text(url)
            )),
            None => out.push_str(&format!("<p{attributes}>{}</p>\n", text(url))),
        }
    }

    // ── Inline ───────────────────────────────────────────────────────────────

    /// Runs as HTML. Raw runs are source markup, possibly split across runs
    /// (`<span style="…">` · `text` · `</span>`), so the whole fragment goes
    /// through the sanitiser at once, the renderer's own tags included.
    fn inline(&self, runs: &[InlineText]) -> String {
        let mut fragment = String::new();
        let mut formulas = Vec::new();
        for run in runs {
            if let Some(label) = run.styles.iter().find_map(|style| match style {
                InlineStyle::Footnote(label) => Some(label),
                _ => None,
            }) {
                let number = self.number_of(label);
                fragment.push_str(&format!(
                    "<sup><a href=\"#{}\">{number}</a></sup>",
                    note_anchor(number)
                ));
                continue;
            }
            if run.styles.contains(&InlineStyle::Comment) {
                continue;
            }
            if run.styles.contains(&InlineStyle::Raw) {
                fragment.push_str(&run.content.replace(FORMULA_PLACE, ""));
                continue;
            }
            let mut closes: Vec<&str> = Vec::new();
            // A picture in the text is a link to it: a page fetches nothing.
            let picture = run.styles.iter().find_map(|style| match style {
                InlineStyle::Image(url) => Some(url.as_str()),
                _ => None,
            });
            let href = run
                .styles
                .iter()
                .find_map(|style| match style {
                    InlineStyle::Link(url) => Some(url.as_str()),
                    _ => None,
                })
                .or(picture);
            // A mention of an unpublished leaf usually reads as its title:
            // the whole run goes, not only its link.
            if href.is_some_and(|url| self.leads_to_unpublished(url)) {
                continue;
            }
            if let Some(href) = href.and_then(|url| self.link_href(url)) {
                fragment.push_str(&format!("<a href=\"{}\">", attr(&href)));
                closes.push("</a>");
            }
            let colour = run.styles.iter().find_map(|style| match style {
                InlineStyle::Color(name) => text_colour::canonical(name),
                _ => None,
            });
            if let Some(name) = colour {
                fragment.push_str(&format!("<span class=\"c-{name}\">"));
                closes.push("</span>");
            }
            let band = run.styles.iter().find_map(|style| match style {
                InlineStyle::Highlight(name) => Some(highlight::canonical(name)),
                _ => None,
            });
            if let Some(name) = band {
                let class = if name.is_empty() { "yellow" } else { name };
                fragment.push_str(&format!("<mark class=\"m-{class}\">"));
                closes.push("</mark>");
            }
            for (style, open, close) in [
                (InlineStyle::Bold, "<strong>", "</strong>"),
                (InlineStyle::Italic, "<em>", "</em>"),
                (InlineStyle::Underline, "<u>", "</u>"),
                (InlineStyle::Strikethrough, "<s>", "</s>"),
                (InlineStyle::Code, "<code>", "</code>"),
            ] {
                if run.styles.contains(&style) {
                    fragment.push_str(open);
                    closes.push(close);
                }
            }
            if run.styles.contains(&InlineStyle::Math) {
                formulas.push(formula(&run.content, MathDisplay::Inline));
                fragment.push(FORMULA_PLACE);
            } else {
                push_text_with_breaks(&mut fragment, &run.content.replace(FORMULA_PLACE, ""));
            }
            for close in closes.iter().rev() {
                fragment.push_str(close);
            }
        }
        with_formulas(&sanitize(&fragment, Flow::Inline), formulas)
    }

    fn link_href(&self, url: &str) -> Option<String> {
        let Some(link) = LeafLink::parse(url) else {
            return external_href(url).map(str::to_string);
        };
        self.places
            .href(&link)
            .or_else(|| self.published_href(link.leaf?))
    }

    fn leads_to_unpublished(&self, url: &str) -> bool {
        !self.is_on_paper()
            && LeafLink::parse(url).is_some_and(|link| {
                link.leaf
                    .is_some_and(|id| self.published_href(id).is_none())
                    && self.places.href(&link).is_none()
            })
    }

    // ── Verses ───────────────────────────────────────────────────────────────

    fn verse(
        &self,
        block: &Block,
        reference: &str,
        stored: Option<&VersePassage>,
        out: &mut String,
    ) {
        let Ok(parsed) = VerseReference::parse(reference) else {
            out.push_str(&format!(
                "<p{}>{}</p>\n",
                self.attributes(block, &["placeholder"], false),
                text(self.strings.verse_invalid)
            ));
            return;
        };
        // The cache is refreshed when the corpus changes; the block keeps
        // the text from when it was last fetched.
        let passage = self
            .context
            .verses
            .passage(reference)
            .or_else(|| stored.cloned());
        let label = passage
            .as_ref()
            .map_or_else(|| parsed.to_string(), VersePassage::label);
        out.push_str(&format!(
            "<figure{}>\n<figcaption class=\"verse-label\">{} <span class=\"verse-attribution\">— {}</span></figcaption>\n",
            self.attributes(block, &["verse"], false),
            text(&label),
            text(ONT_ATTRIBUTION)
        ));
        match passage {
            Some(passage) => {
                out.push_str("<div class=\"verse-text\" lang=\"fr\" dir=\"ltr\">");
                for (i, verse) in passage.verses.iter().enumerate() {
                    if i > 0 {
                        out.push(' ');
                    }
                    out.push_str(&format!("<span class=\"verse-n\">{}</span>", verse.n));
                    self.passage_runs(&verse.runs, out);
                }
                out.push_str("</div>\n");
            }
            None => out.push_str(&format!(
                "<p class=\"verse-text\">{}</p>\n",
                text(self.strings.verse_unavailable)
            )),
        }
        out.push_str(&format!(
            "<p class=\"verse-source\"><a href=\"{}\" rel=\"noopener noreferrer\">{}</a></p>\n</figure>\n",
            attr(&parsed.web_url()),
            text(self.strings.read_on_ont)
        ));
    }

    fn passage_runs(&self, runs: &[PassageRun], out: &mut String) {
        for run in runs {
            match run {
                PassageRun::Text {
                    text: content,
                    italic,
                    strong,
                    tone,
                } => {
                    let mut closes = Vec::new();
                    let tone_class = match tone {
                        RunTone::Plain => None,
                        RunTone::Term => Some("term"),
                        RunTone::Name => Some("name"),
                        RunTone::CrossReference => Some("xref"),
                    };
                    if let Some(class) = tone_class {
                        out.push_str(&format!("<span class=\"{class}\">"));
                        closes.push("</span>");
                    }
                    if *strong {
                        out.push_str("<strong>");
                        closes.push("</strong>");
                    }
                    if *italic {
                        out.push_str("<em>");
                        closes.push("</em>");
                    }
                    push_text(out, content);
                    for close in closes.iter().rev() {
                        out.push_str(close);
                    }
                }
                // The ONT reader's form: (translit / עברית), the Hebrew
                // isolated so its right-to-left run cannot reorder the line.
                PassageRun::Hebrew {
                    transliteration,
                    hebrew,
                } => {
                    let hebrew = format!("<bdi lang=\"he\" dir=\"rtl\">{}</bdi>", text(hebrew));
                    match transliteration {
                        Some(t) => out
                            .push_str(&format!("(<i lang=\"he-Latn\">{}</i> / {hebrew})", text(t))),
                        None => out.push_str(&hebrew),
                    }
                }
                // Closed by default, opened on a tap — `<details>` does it
                // without a line of script.
                PassageRun::Gloss { runs } => {
                    out.push_str(&format!(
                        "<details class=\"gloss\"><summary title=\"{0}\" aria-label=\"{0}\">[…]</summary><span class=\"gloss-text\">",
                        attr(self.strings.gloss)
                    ));
                    self.passage_runs(runs, out);
                    out.push_str("</span></details>");
                }
                PassageRun::LineBreak => out.push_str("<br>"),
            }
        }
    }
}

struct Note {
    label: String,
    html: String,
}

fn note_anchor(number: usize) -> String {
    format!("note-{number}")
}

/// Every leaf this leaf's page would link to, published or not: sub-page
/// blocks, leaf embeds and inline mentions, in the title and at any depth.
/// When one of them is published or unpublished, this page changes.
pub fn linked_leaves(leaf: &Leaf) -> BTreeSet<Uuid> {
    fn sub_pages(blocks: &[Block], out: &mut BTreeSet<Uuid>) {
        for block in blocks {
            if let BlockContent::Leaf { id } = &block.content {
                out.insert(*id);
            }
            sub_pages(&block.children, out);
        }
    }
    let mut out: BTreeSet<Uuid> = leaf_links(leaf)
        .into_iter()
        .filter_map(|link| link.leaf)
        .collect();
    sub_pages(&leaf.blocks, &mut out);
    out.remove(&leaf.id);
    out
}

/// The blocks of the page its own links lead to, in the order they are met.
/// Only they carry an anchor.
struct Places<'a> {
    leaf: &'a Leaf,
    targets: Vec<Uuid>,
}

impl<'a> Places<'a> {
    fn of(leaf: &'a Leaf) -> Self {
        let mut places = Self {
            leaf,
            targets: Vec::new(),
        };
        for link in leaf_links(leaf) {
            if let Some(target) = places.target(&link)
                && !places.targets.contains(&target)
            {
                places.targets.push(target);
            }
        }
        places
    }

    fn target(&self, link: &LeafLink) -> Option<Uuid> {
        if link.leaf.is_some_and(|id| id != self.leaf.id) {
            return None;
        }
        let blocks = place::section(&self.leaf.blocks, self.leaf.id, link.place.as_deref()?);
        blocks.first().map(|block| block.id)
    }

    /// The heading's words, or the first ones of a block that has no name.
    fn words(&self, link: &LeafLink) -> Option<String> {
        const LONGEST: usize = 80;
        if link.reference().is_none() {
            return Some(link.title(""));
        }
        let blocks = place::section(&self.leaf.blocks, self.leaf.id, link.place.as_deref()?);
        let words: String = blocks
            .first()?
            .content
            .rich_texts()
            .into_iter()
            .flatten()
            .map(|run| run.content.as_str())
            .collect();
        let mut start: String = words.chars().take(LONGEST).collect();
        if start.len() < words.len() {
            start.push('…');
        }
        (!start.trim().is_empty()).then_some(start)
    }

    fn anchor(&self, block: Uuid) -> Option<String> {
        let position = self.targets.iter().position(|target| *target == block)?;
        Some(format!("place-{}", position + 1))
    }

    fn href(&self, link: &LeafLink) -> Option<String> {
        self.target(link)
            .and_then(|block| self.anchor(block))
            .map(|anchor| format!("#{anchor}"))
    }
}

/// A page URL as the server builds them: `http(s)://<host>/<page id>`, with
/// nothing that could leave an attribute.
fn is_page_url(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let Some((host, page_id)) = rest.rsplit_once('/') else {
        return false;
    };
    !host.is_empty()
        && is_page_id(page_id)
        && rest
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '/' | '_'))
        && is_safe_href(url)
}

/// An external link the page may carry: `http(s):` or `mailto:` only. A
/// relative path in a leaf points into the app, not into the page's host.
fn external_href(url: &str) -> Option<&str> {
    let lower = url.to_ascii_lowercase();
    let external = ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme));
    (external && is_safe_href(url)).then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_server_built_page_urls_become_links() {
        let id = "abcdefghijklmnopqrstuvwxyz";
        assert!(is_page_url(&format!("https://pages.pinkha.app/{id}")));
        assert!(is_page_url(&format!("http://127.0.0.1:8787/view/{id}")));
        assert!(!is_page_url(&format!("ftp://pages.pinkha.app/{id}")));
        assert!(!is_page_url("https://pages.pinkha.app/NOT-A-PAGE"));
        assert!(!is_page_url(&format!("https:///{id}")));
        assert!(!is_page_url(&format!("https://x\"onload=/{id}")));
        assert!(!is_page_url(id));
    }

    #[test]
    fn every_kind_of_link_to_a_leaf_is_found() {
        let ids: Vec<Uuid> = (1..=6).map(Uuid::from_u128).collect();
        let mention = |id: Uuid| {
            vec![InlineText {
                content: "x".into(),
                styles: vec![InlineStyle::Link(format!("pinkha://leaf/{id}"))],
            }]
        };
        let mut leaf = Leaf::new(mention(ids[0]));
        let mut quote = Block::new(BlockContent::Quote {
            icon: None,
            text: mention(ids[1]),
        });
        quote
            .children
            .push(Block::new(BlockContent::Leaf { id: ids[2] }));
        leaf.blocks = vec![
            quote,
            Block::new(BlockContent::Embed {
                url: format!("pinkha://doc/{}", ids[3]),
            }),
            Block::new(BlockContent::Image {
                file: "a.png".into(),
                caption: mention(ids[4]),
                width: crate::domain::leaf::ImageWidth::Full,
            }),
            Block::new(BlockContent::Todo {
                text: mention(ids[5]),
                done: false,
            }),
            Block::new(BlockContent::Leaf { id: leaf.id }),
            Block::new(BlockContent::Embed {
                url: "https://example.com".into(),
            }),
            Block::new(BlockContent::Divider),
        ];
        let found: Vec<Uuid> = linked_leaves(&leaf).into_iter().collect();
        let mut expected = ids.clone();
        expected.sort();
        assert_eq!(found, expected, "and never the leaf itself");
    }

    #[test]
    fn local_files_are_told_apart_from_urls_symbols_and_presets() {
        assert!(is_local_file("3202ea4c-9e30-4214-853c-7f78d363559a.png"));
        assert!(is_local_file("_assets/a.jpg"));
        assert!(!is_local_file("https://x/a.png"));
        assert!(!is_local_file("sf:book.fill"));
        assert!(!is_local_file("cover.clay"));
        assert!(!is_local_file("📕"));
        assert!(!is_local_file("a b.png"));
        assert!(!is_local_file(".png"));
    }

    #[test]
    fn only_absolute_external_links_survive() {
        assert_eq!(external_href("https://a.b"), Some("https://a.b"));
        assert_eq!(external_href("MAILTO:a@b.c"), Some("MAILTO:a@b.c"));
        assert_eq!(external_href("/relative"), None);
        assert_eq!(external_href("javascript:alert(1)"), None);
        assert_eq!(external_href("obsidian://open?vault=x"), None);
    }
}
