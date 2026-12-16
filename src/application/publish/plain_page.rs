//! A plain page for a leaf: the stand-in until the reading renderer
//! (`render_page`) lands, then replaced by it behind the same
//! [`PageSource`](super::PageSource).
//!
//! It already keeps the rules of PUBLISH-API § 6: a complete UTF-8 document,
//! no JavaScript, everything escaped, dark mode with ≥ 7:1 contrast,
//! `noindex`, `rel="noopener noreferrer"` on outside links, raster images
//! only, served from `/<page id>/<name>`.

use std::collections::HashMap;

use publish_api::AssetKind;
use uuid::Uuid;

use super::error::PublishError;
use super::page::{PageAsset, RenderedPage};
use crate::domain::leaf::{Block, BlockContent, InlineStyle, InlineText, Leaf};

/// #1a1a1a on #fdfdfb and #ececec on #161616 both exceed 14:1.
const STYLE: &str = "\
:root{color-scheme:light dark;--fg:#1a1a1a;--bg:#fdfdfb;--muted:#3d3d3d}\
@media (prefers-color-scheme: dark){:root{--fg:#ececec;--bg:#161616;--muted:#cfcfcf}}\
body{margin:0;background:var(--bg);color:var(--fg);font:1.125rem/1.6 -apple-system,system-ui,sans-serif}\
main{max-width:42rem;margin:0 auto;padding:2rem 1rem}\
a{color:inherit}blockquote{margin:0;padding-left:1rem;border-left:3px solid var(--muted)}\
pre{overflow-x:auto;white-space:pre-wrap}img{max-width:100%;height:auto}\
.children{margin-left:1.5rem}";

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn is_web_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

fn outside_link(url: &str, label: &str) -> String {
    format!(
        "<a href=\"{}\" rel=\"noopener noreferrer\">{label}</a>",
        escape(url)
    )
}

fn inline(spans: &[InlineText]) -> String {
    spans
        .iter()
        .map(|span| {
            let mut html = escape(&span.content);
            for style in &span.styles {
                html = match style {
                    InlineStyle::Bold => format!("<strong>{html}</strong>"),
                    InlineStyle::Italic => format!("<em>{html}</em>"),
                    InlineStyle::Underline => format!("<u>{html}</u>"),
                    InlineStyle::Strikethrough => format!("<s>{html}</s>"),
                    InlineStyle::Link(url) if is_web_url(url) => outside_link(url, &html),
                    _ => html,
                };
            }
            html
        })
        .collect()
}

fn plain(spans: &[InlineText]) -> String {
    spans.iter().map(|span| span.content.as_str()).collect()
}

struct Renderer<'a> {
    page_id: &'a str,
    linked: &'a HashMap<Uuid, String>,
    image: &'a ImageLoader<'a>,
    page: RenderedPage,
    /// The first image that must not travel: the whole page is refused.
    refusal: Option<PublishError>,
}

impl Renderer<'_> {
    fn block(&mut self, block: &Block, out: &mut String) {
        match &block.content {
            BlockContent::Text(text) if !text.is_empty() => {
                out.push_str(&format!("<p>{}</p>", inline(text)));
            }
            BlockContent::Text(_) | BlockContent::Breadcrumb | BlockContent::Book { .. } => {}
            BlockContent::Heading { text, level } => {
                // The leaf title is the only h1.
                let level = (*level).clamp(1, 3) + 1;
                out.push_str(&format!("<h{level}>{}</h{level}>", inline(text)));
            }
            BlockContent::Quote { text, .. } => {
                out.push_str(&format!("<blockquote><p>{}</p></blockquote>", inline(text)));
            }
            BlockContent::Divider => out.push_str("<hr>"),
            BlockContent::Todo { text, done } => {
                let mark = if *done { "☑" } else { "☐" };
                out.push_str(&format!("<p>{mark} {}</p>", inline(text)));
            }
            BlockContent::BulletedListItem(text) => {
                out.push_str(&format!("<ul><li>{}</li></ul>", inline(text)));
            }
            BlockContent::NumberedListItem(text) => {
                out.push_str(&format!("<ol><li>{}</li></ol>", inline(text)));
            }
            BlockContent::Code { text, .. } => {
                out.push_str(&format!("<pre><code>{}</code></pre>", escape(text)));
            }
            BlockContent::Leaf { id } => {
                if let Some(url) = self.linked.get(id) {
                    out.push_str(&format!("<p><a href=\"{}\">↗</a></p>", escape(url)));
                }
            }
            BlockContent::Embed { url } if is_web_url(url) => {
                out.push_str(&format!("<p>{}</p>", outside_link(url, &escape(url))));
            }
            BlockContent::Embed { .. } => {}
            BlockContent::Image { file, caption, .. } => self.image(file, caption, out),
            BlockContent::Verse { reference, passage } => {
                let text = passage
                    .as_ref()
                    .map(|passage| passage.plain_text())
                    .unwrap_or_else(|| reference.clone());
                out.push_str(&format!(
                    "<blockquote><p>{}</p></blockquote>",
                    escape(&text)
                ));
            }
            BlockContent::Raw { markdown } => {
                out.push_str(&format!("<p>{}</p>", escape(markdown)));
            }
        }
        if !block.children.is_empty() {
            out.push_str("<div class=\"children\">");
            for child in &block.children {
                self.block(child, out);
            }
            out.push_str("</div>");
        }
    }

    fn image(&mut self, file: &str, caption: &[InlineText], out: &mut String) {
        if self.refusal.is_some() {
            return;
        }
        let asset = match (self.image)(file) {
            Ok(Some(asset)) => asset,
            Ok(None) => return,
            Err(refusal) => {
                self.refusal = Some(refusal);
                return;
            }
        };
        let name = self.page.add_asset(asset);
        out.push_str(&format!(
            "<figure><img src=\"/{}/{name}\" alt=\"{}\">",
            self.page_id,
            escape(&plain(caption))
        ));
        if !caption.is_empty() {
            out.push_str(&format!("<figcaption>{}</figcaption>", inline(caption)));
        }
        out.push_str("</figure>");
    }
}

/// Gives the page asset of an image block's file, by its name — its bytes
/// already cleaned of any location, its name computed from those bytes.
/// `Ok(None)`: the image stays out of the page (missing, or a format pages
/// do not carry). `Err`: the whole page must not be published.
pub type ImageLoader<'a> = dyn Fn(&str) -> Result<Option<PageAsset>, PublishError> + 'a;

/// The asset for raster bytes in a format pages carry (JPEG, PNG, GIF,
/// WebP), by extension; none for anything else (HEIC, SVG, AVIF…).
pub fn raster_asset(bytes: Vec<u8>, extension: &str) -> Option<PageAsset> {
    let kind = AssetKind::from_extension(&extension.to_ascii_lowercase())?;
    Some(PageAsset::new(bytes, kind))
}

/// Renders `leaf` as its page. `image` turns an image block's file into
/// its asset, or refuses the page.
pub fn render_plain_page(
    leaf: &Leaf,
    page_id: &str,
    linked: &HashMap<Uuid, String>,
    image: &ImageLoader<'_>,
) -> Result<RenderedPage, PublishError> {
    let mut renderer = Renderer {
        page_id,
        linked,
        image,
        page: RenderedPage::default(),
        refusal: None,
    };
    let title = escape(&plain(&leaf.title));
    let mut body = String::new();
    for block in &leaf.blocks {
        renderer.block(block, &mut body);
    }
    let html = format!(
        "<!doctype html><html lang=\"und\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
<meta name=\"color-scheme\" content=\"dark light\">\
<meta name=\"robots\" content=\"noindex\">\
<title>{title}</title><style>{STYLE}</style></head>\
<body><main><h1>{title}</h1>{body}</main></body></html>"
    );
    if let Some(refusal) = renderer.refusal {
        return Err(refusal);
    }
    let mut page = renderer.page;
    page.html = html.into_bytes();
    Ok(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::leaf::ImageWidth;

    fn text(content: &str) -> Vec<InlineText> {
        vec![InlineText {
            content: content.into(),
            styles: vec![],
        }]
    }

    fn block(content: BlockContent) -> Block {
        Block::new(content)
    }

    fn leaf(blocks: Vec<Block>) -> Leaf {
        let mut leaf = Leaf::new(text("Title <x>"));
        leaf.blocks = blocks;
        leaf
    }

    fn render(leaf: &Leaf, linked: &HashMap<Uuid, String>) -> (String, RenderedPage) {
        let page = render_plain_page(leaf, "pageid", linked, &|file| {
            if file == "missing.jpg" {
                return Ok(None);
            }
            let extension = file.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
            Ok(raster_asset(
                file.to_ascii_lowercase().into_bytes(),
                extension,
            ))
        })
        .unwrap_or_default();
        (
            String::from_utf8(page.html.clone()).unwrap_or_default(),
            page,
        )
    }

    #[test]
    fn the_page_keeps_the_contract_rules() {
        let (html, page) = render(
            &leaf(vec![block(BlockContent::Text(vec![InlineText {
                content: "<script>alert(1)</script>".into(),
                styles: vec![InlineStyle::Link("javascript:alert(1)".into())],
            }]))]),
            &HashMap::new(),
        );
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("color-scheme\" content=\"dark light"));
        assert!(html.contains("prefers-color-scheme: dark"));
        assert!(html.contains("noindex"));
        assert!(!html.contains("<script"));
        assert!(!html.contains("href=\"javascript"));
        assert!(html.contains("<h1>Title &lt;x&gt;</h1>"));
        assert!(page.assets().is_empty());
    }

    #[test]
    fn every_block_kind_renders_without_panicking() {
        let child_leaf = Uuid::new_v4();
        let mut parent = block(BlockContent::Text(vec![InlineText {
            content: "styled".into(),
            styles: vec![
                InlineStyle::Bold,
                InlineStyle::Italic,
                InlineStyle::Underline,
                InlineStyle::Strikethrough,
                InlineStyle::Color("red".into()),
                InlineStyle::Link("https://example.com".into()),
            ],
        }]));
        parent.children.push(block(BlockContent::Divider));
        let blocks = vec![
            parent,
            block(BlockContent::Text(vec![])),
            block(BlockContent::Heading {
                text: text("H"),
                level: 9,
            }),
            block(BlockContent::Quote {
                icon: None,
                text: text("q"),
            }),
            block(BlockContent::Todo {
                text: text("t"),
                done: true,
            }),
            block(BlockContent::Todo {
                text: text("u"),
                done: false,
            }),
            block(BlockContent::Breadcrumb),
            block(BlockContent::Book { id: Uuid::new_v4() }),
            block(BlockContent::BulletedListItem(text("b"))),
            block(BlockContent::NumberedListItem(text("n"))),
            block(BlockContent::Code {
                language: "rust".into(),
                text: "a < b".into(),
            }),
            block(BlockContent::Leaf { id: child_leaf }),
            block(BlockContent::Leaf { id: Uuid::new_v4() }),
            block(BlockContent::Embed {
                url: "https://example.org".into(),
            }),
            block(BlockContent::Embed {
                url: "pinkha://leaf/x".into(),
            }),
            block(BlockContent::Verse {
                reference: "bereshit/bereshit-1?v=1".into(),
                passage: None,
            }),
            block(BlockContent::Raw {
                markdown: "| a |".into(),
            }),
        ];
        let linked = HashMap::from([(child_leaf, "https://pages.test/child".to_string())]);
        let (html, _) = render(&leaf(blocks), &linked);
        assert!(html.contains("<strong>"));
        assert!(html.contains("rel=\"noopener noreferrer\""));
        assert!(html.contains("<h4>H</h4>"));
        assert!(html.contains("☑ t") && html.contains("☐ u"));
        assert!(html.contains("a &lt; b"));
        assert!(html.contains("https://pages.test/child"));
        assert!(!html.contains("pinkha://"));
        assert!(html.contains("bereshit"));
        assert!(html.contains("class=\"children\"><hr>"));
    }

    #[test]
    fn raster_images_travel_and_others_stay_home() {
        let image = |file: &str, caption: &str| {
            block(BlockContent::Image {
                file: file.into(),
                caption: text(caption),
                width: ImageWidth::Full,
            })
        };
        let (html, page) = render(
            &leaf(vec![
                image("a.JPG", "A cat"),
                image("a.JPG", ""),
                image("b.heic", ""),
                image("c.svg", ""),
                image("missing.jpg", ""),
                image("noextension", ""),
            ]),
            &HashMap::new(),
        );
        assert_eq!(page.assets().len(), 1, "same image twice is one asset");
        let name = &page.assets()[0].name;
        assert!(name.ends_with(".jpg"));
        assert!(html.contains(&format!("src=\"/pageid/{name}\" alt=\"A cat\"")));
        assert!(html.contains("<figcaption>A cat</figcaption>"));
        assert_eq!(html.matches("<img").count(), 2);
    }

    #[test]
    fn an_image_that_must_not_travel_refuses_the_whole_page() {
        let page = leaf(vec![
            block(BlockContent::Image {
                file: "a.jpg".into(),
                caption: vec![],
                width: ImageWidth::Full,
            }),
            block(BlockContent::Image {
                file: "gps.jpg".into(),
                caption: vec![],
                width: ImageWidth::Full,
            }),
        ]);
        let calls = std::cell::Cell::new(0);
        let result = render_plain_page(&page, "pageid", &HashMap::new(), &|file| {
            calls.set(calls.get() + 1);
            if file == "gps.jpg" {
                Err(PublishError::ImageLocation(file.into()))
            } else {
                Ok(raster_asset(b"clean".to_vec(), "jpg"))
            }
        });
        assert_eq!(result, Err(PublishError::ImageLocation("gps.jpg".into())));
        assert_eq!(calls.get(), 2);
        assert!(raster_asset(b"x".to_vec(), "heic").is_none());
        assert!(raster_asset(b"x".to_vec(), "PNG").is_some());
    }
}
