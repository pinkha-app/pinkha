//! The page renderer against the public API: every block kind and inline
//! style, the XSS corpus, the golden sample, and arbitrary leaves
//! (`utilities/docs/PAGES.md`).

mod page_support;
mod vault_support;

use std::collections::HashMap;

use pinkha::application::page::{
    DiagramPicture, Language, Medium, PageResources, RenderError, render_page,
};
use pinkha::domain::callout::CalloutFold;
use pinkha::domain::leaf::{
    Block, BlockContent, ImageWidth, InlineStyle, InlineText, Leaf, ReaderSettings,
};
use pinkha::domain::table::{ColumnAlignment, Table};
use pinkha::domain::verse::{PassageRun, PassageVerse, RunTone, VersePassage};
use proptest::prelude::*;
use publish_api::Limits;
use uuid::Uuid;

use page_support::{OTHER_PAGE_URL, PAGE_ID, audit, gradient_png, pixel_gif};
use vault_support::SampleVault;
use vault_support::zones::PARIS;

fn run(content: &str, styles: Vec<InlineStyle>) -> Vec<InlineText> {
    vec![InlineText {
        content: content.into(),
        styles,
    }]
}

fn leaf_with(blocks: Vec<Block>) -> Leaf {
    let mut leaf = Leaf::new(run("Une feuille", vec![]));
    leaf.id = Uuid::from_u128(1);
    leaf.blocks = blocks;
    leaf
}

fn block(content: BlockContent) -> Block {
    let mut b = Block::new(content);
    b.id = Uuid::nil();
    b
}

fn resources() -> PageResources {
    let mut r = PageResources::default();
    r.images.insert(
        "photo.png".into(),
        gradient_png(4, 3, [200, 80, 40], [40, 80, 200]),
    );
    r.images.insert("pixel.gif".into(), pixel_gif());
    r.images
        .insert("drawing.svg".into(), b"<svg onload='x'/>".to_vec());
    r.images
        .insert("shot.heic".into(), b"\0\0\0\x18ftypheic\0\0\0\0".to_vec());
    r
}

fn render(leaf: &Leaf, r: &PageResources) -> String {
    let page = render_page(leaf, &r.context(PAGE_ID, Language::French, None)).expect("renders");
    audit(&page.html, PAGE_ID).unwrap_or_else(|e| panic!("{e}\n{}", page.html));
    page.html
}

/// The `<main>` of a page, without the header: what the blocks wrote.
fn body(html: &str) -> &str {
    let start = html.find("</header>\n").expect("header") + "</header>\n".len();
    let end = html.find("</main>").expect("main");
    &html[start..end]
}

// ── One test per block kind ──────────────────────────────────────────────────

#[test]
fn text_headings_and_dividers() {
    let leaf = leaf_with(vec![
        block(BlockContent::Text(run("Un\nparagraphe <b>", vec![]))),
        block(BlockContent::Text(vec![])),
        block(BlockContent::Heading {
            text: run("Grand", vec![]),
            level: 1,
        }),
        block(BlockContent::Heading {
            text: run("Moyen", vec![]),
            level: 2,
        }),
        block(BlockContent::Heading {
            text: run("Petit", vec![]),
            level: 3,
        }),
        block(BlockContent::Heading {
            text: run("Quatre", vec![]),
            level: 4,
        }),
        block(BlockContent::Heading {
            text: run("Cinq", vec![]),
            level: 5,
        }),
        block(BlockContent::Heading {
            text: run("Hors bornes", vec![]),
            level: 9,
        }),
        block(BlockContent::Divider),
    ]);
    let html = render(&leaf, &resources());
    assert_eq!(
        body(&html),
        "<p dir=\"auto\">Un<br>paragraphe &lt;b&gt;</p>\n\
<p dir=\"auto\"><br></p>\n\
<h2 dir=\"auto\">Grand</h2>\n<h3 dir=\"auto\">Moyen</h3>\n<h4 dir=\"auto\">Petit</h4>\n\
<h5 dir=\"auto\">Quatre</h5>\n<h6 dir=\"auto\">Cinq</h6>\n<h6 class=\"level-6\" dir=\"auto\">Hors bornes</h6>\n<hr>\n"
    );
}

#[test]
fn inline_code_is_literal_and_keeps_its_other_styles() {
    let leaf = leaf_with(vec![block(BlockContent::Text(vec![InlineText {
        content: "a <b> **c**".into(),
        styles: vec![InlineStyle::Code, InlineStyle::Bold],
    }]))]);
    assert_eq!(
        body(&render(&leaf, &resources())),
        "<p dir=\"auto\"><strong><code>a &lt;b&gt; **c**</code></strong></p>\n"
    );
}

#[test]
fn lists_group_consecutive_items_and_nest_children() {
    let mut parent = block(BlockContent::BulletedListItem(run("puce", vec![])));
    parent
        .children
        .push(block(BlockContent::BulletedListItem(run("enfant", vec![]))));
    let leaf = leaf_with(vec![
        parent,
        block(BlockContent::BulletedListItem(run("autre", vec![]))),
        block(BlockContent::NumberedListItem(run("un", vec![]))),
        block(BlockContent::NumberedListItem(run("deux", vec![]))),
        block(BlockContent::Todo {
            text: run("à faire", vec![]),
            done: false,
        }),
        block(BlockContent::Todo {
            text: run("fait", vec![]),
            done: true,
        }),
    ]);
    let html = render(&leaf, &resources());
    assert_eq!(
        body(&html),
        "<ul>\n<li dir=\"auto\">puce\n<ul>\n<li dir=\"auto\">enfant</li>\n</ul>\n</li>\n<li dir=\"auto\">autre</li>\n</ul>\n\
<ol>\n<li dir=\"auto\">un</li>\n<li dir=\"auto\">deux</li>\n</ol>\n\
<ul class=\"todo\">\n\
<li class=\"open\" dir=\"auto\"><span class=\"box\" role=\"img\" aria-label=\"À faire\"></span><div class=\"todo-body\"><span class=\"todo-text\">à faire</span></div></li>\n\
<li class=\"done\" dir=\"auto\"><span class=\"box\" role=\"img\" aria-label=\"Fait\">✓</span><div class=\"todo-body\"><span class=\"todo-text\">fait</span></div></li>\n\
</ul>\n"
    );
    assert!(
        !html.contains("<input"),
        "checkboxes are drawn, never form elements"
    );
}

#[test]
fn quotes_and_callouts() {
    let leaf = leaf_with(vec![
        block(BlockContent::Quote {
            icon: None,
            text: run("Une citation", vec![]),
        }),
        block(BlockContent::Quote {
            icon: Some("💡".into()),
            text: run("Un encadré", vec![]),
        }),
        block(BlockContent::Quote {
            icon: Some("sf:lightbulb".into()),
            text: run("Symbole", vec![]),
        }),
    ]);
    assert_eq!(
        body(&render(&leaf, &resources())),
        "<blockquote dir=\"auto\">Une citation</blockquote>\n\
<div class=\"callout\" dir=\"auto\"><span class=\"callout-icon\" aria-hidden=\"true\">💡</span><div class=\"callout-text\">Un encadré</div></div>\n\
<div class=\"callout\" dir=\"auto\"><div class=\"callout-text\">Symbole</div></div>\n"
    );
}

#[test]
fn code_keeps_its_text_and_reads_left_to_right() {
    let leaf = leaf_with(vec![block(BlockContent::Code {
        language: "Rust\"><script>".into(),
        text: "fn main() {\n    if a < b && c { }\n}".into(),
    })]);
    assert_eq!(
        body(&render(&leaf, &resources())),
        "<pre dir=\"ltr\"><code class=\"language-rustscript\">fn main() {\n    if a &lt; b &amp;&amp; c { }\n}</code></pre>\n"
    );
}

#[test]
fn images_keep_their_width_and_caption_and_are_named_by_content() {
    let leaf = leaf_with(vec![
        block(BlockContent::Image {
            file: "photo.png".into(),
            caption: run("Un coucher", vec![InlineStyle::Bold]),
            width: ImageWidth::Small,
        }),
        block(BlockContent::Image {
            file: "photo.png".into(),
            caption: vec![],
            width: ImageWidth::Medium,
        }),
        block(BlockContent::Image {
            file: "pixel.gif".into(),
            caption: vec![],
            width: ImageWidth::Full,
        }),
    ]);
    let r = resources();
    let page = render_page(&leaf, &r.context(PAGE_ID, Language::French, None)).expect("page");
    audit(&page.html, PAGE_ID).expect("audit");
    assert_eq!(page.assets.len(), 2, "one asset per distinct image");
    let png = page
        .assets
        .iter()
        .find(|a| a.name.ends_with(".png"))
        .expect("png");
    assert_eq!(png.name, format!("{}.png", png.sha256));
    assert_eq!(png.content_type, "image/png");
    let src = format!("/{PAGE_ID}/{}", png.name);
    let body = body(&page.html);
    assert!(body.contains(&format!(
        "<figure class=\"image w-small\"><img src=\"{src}\" alt=\"Un coucher\" loading=\"lazy\" decoding=\"async\"><figcaption dir=\"auto\"><strong>Un coucher</strong></figcaption></figure>"
    )));
    assert!(body.contains(&format!(
        "<figure class=\"image w-medium\"><img src=\"{src}\" alt=\"\""
    )));
    assert!(body.contains("class=\"image w-full\""));
    assert_eq!(page.manifest.assets.len(), 2);
    let names: Vec<&str> = page
        .manifest
        .assets
        .iter()
        .map(|a| a.name.as_str())
        .collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted, "assets in name order");
    page.manifest
        .validate(&Limits::default())
        .expect("valid manifest");
    let json = serde_json::to_string(&page.manifest).expect("json");
    assert!(
        !json.contains("content_type"),
        "the content type is not on the wire"
    );
}

#[test]
fn a_free_image_width_is_its_share_of_the_column_and_no_image_outgrows_the_screen() {
    let leaf = leaf_with(vec![block(BlockContent::Image {
        file: "photo.png".into(),
        caption: vec![],
        width: ImageWidth::from_pixels(300),
    })]);
    let html = render(&leaf, &resources());
    assert!(
        body(&html).contains("<figure class=\"image w-free\"><img style=\"width:41.667%\" src="),
        "{}",
        body(&html)
    );
    // A tall screenshot is bounded by the screen, and never squashed by it.
    let rule = html
        .split("figure.image img{")
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .expect("the image rule");
    assert!(rule.contains("max-height:80vh") && rule.contains("object-fit:contain"));
}

#[test]
fn refused_and_missing_images_are_typed_errors() {
    let r = resources();
    let image = |file: &str| {
        leaf_with(vec![block(BlockContent::Image {
            file: file.into(),
            caption: vec![],
            width: ImageWidth::Full,
        })])
    };
    let ctx = r.context(PAGE_ID, Language::French, None);
    assert_eq!(
        render_page(&image("drawing.svg"), &ctx),
        Err(RenderError::UnsupportedImage {
            file: "drawing.svg".into(),
            format: "svg".into()
        })
    );
    assert_eq!(
        render_page(&image("shot.heic"), &ctx),
        Err(RenderError::UnsupportedImage {
            file: "shot.heic".into(),
            format: "heic".into()
        })
    );
    assert_eq!(
        render_page(&image("gone.jpg"), &ctx),
        Err(RenderError::MissingImage {
            file: "gone.jpg".into()
        })
    );
    let mut cover = leaf_with(vec![]);
    cover.cover = Some("drawing.svg".into());
    assert!(matches!(
        render_page(&cover, &ctx),
        Err(RenderError::UnsupportedImage { .. })
    ));
    for error in [
        RenderError::MissingImage {
            file: "a.jpg".into(),
        },
        RenderError::UnsupportedImage {
            file: "a.svg".into(),
            format: "svg".into(),
        },
        RenderError::InvalidPageId {
            page_id: "x".into(),
        },
    ] {
        assert!(!error.to_string().is_empty());
    }
}

#[test]
fn the_page_id_and_the_limits_are_checked() {
    let r = resources();
    let leaf = leaf_with(vec![]);
    let ctx = r.context("../etc/passwd", Language::French, None);
    assert!(matches!(
        render_page(&leaf, &ctx),
        Err(RenderError::InvalidPageId { .. })
    ));
    let mut ctx = r.context(PAGE_ID, Language::French, None);
    ctx.limits = Limits {
        max_html_bytes: 100,
        ..Limits::default()
    };
    let error = render_page(&leaf, &ctx).expect_err("too large");
    assert!(matches!(error, RenderError::TooLarge(_)));
    assert!(error.to_string().contains("limit"));
}

fn passage() -> VersePassage {
    let text = |t: &str, tone| PassageRun::Text {
        text: t.into(),
        italic: false,
        strong: false,
        tone,
    };
    VersePassage {
        book_title: "Bereshit".into(),
        book_french: Some("Genèse".into()),
        unit_number: 1,
        verses: vec![
            PassageVerse {
                n: 1,
                runs: vec![
                    text("Quand ", RunTone::Plain),
                    PassageRun::Hebrew {
                        transliteration: Some("bereshit".into()),
                        hebrew: "בְּרֵאשִׁית".into(),
                    },
                    PassageRun::Gloss {
                        runs: vec![text("une note", RunTone::Plain)],
                    },
                    text(" ʾElohim", RunTone::Term),
                ],
            },
            PassageVerse {
                n: 2,
                runs: vec![
                    text("ʿEden", RunTone::Name),
                    PassageRun::LineBreak,
                    PassageRun::Text {
                        text: "voir".into(),
                        italic: true,
                        strong: true,
                        tone: RunTone::CrossReference,
                    },
                    PassageRun::Hebrew {
                        transliteration: None,
                        hebrew: "אֱלֹהִים".into(),
                    },
                ],
            },
        ],
        fingerprint: "f".into(),
    }
}

#[test]
fn verses_show_the_passage_its_attribution_and_a_link() {
    let reference = "bereshit/bereshit-1?v=1-2";
    let leaf = leaf_with(vec![block(BlockContent::Verse {
        reference: reference.into(),
        passage: Some(passage()),
    })]);
    let html = render(&leaf, &resources());
    let body = body(&html);
    assert!(
        body.contains("Bereshit 1:1-2 <span class=\"verse-attribution\">— La Bible ONT</span>")
    );
    assert!(body.contains(
        "(<i lang=\"he-Latn\">bereshit</i> / <bdi lang=\"he\" dir=\"rtl\">בְּרֵאשִׁית</bdi>)"
    ));
    assert!(body.contains("<bdi lang=\"he\" dir=\"rtl\">אֱלֹהִים</bdi>"));
    assert!(body.contains("<details class=\"gloss\"><summary title=\"Note du traducteur\" aria-label=\"Note du traducteur\">[…]</summary><span class=\"gloss-text\">une note</span></details>"));
    assert!(body.contains("<span class=\"term\"> ʾElohim</span>"));
    assert!(body.contains("<span class=\"name\">ʿEden</span><br><span class=\"xref\"><strong><em>voir</em></strong></span>"));
    assert!(body.contains(
        "<a href=\"https://ontbible.com/fr/lire/bereshit/bereshit-1?v=1-2\" rel=\"noopener noreferrer\">Lire sur ontbible.com</a>"
    ));

    // The cache wins over the text stored in the block.
    let mut cached = passage();
    cached.verses.truncate(1);
    let mut r = resources();
    r.passages.insert(reference.into(), cached);
    assert!(body_of(&leaf, &r).contains("Bereshit 1:1 <span"));

    // No text anywhere: the label, the attribution and the link still show.
    let bare = leaf_with(vec![block(BlockContent::Verse {
        reference: reference.into(),
        passage: None,
    })]);
    let html = render(&bare, &resources());
    assert!(html.contains("bereshit/bereshit-1?v=1-2 <span class=\"verse-attribution\">"));
    assert!(html.contains("n’est pas disponible"));

    let broken = leaf_with(vec![block(BlockContent::Verse {
        reference: "../../etc".into(),
        passage: None,
    })]);
    assert!(render(&broken, &resources()).contains("class=\"placeholder\""));
}

fn body_of(leaf: &Leaf, r: &PageResources) -> String {
    body(&render(leaf, r)).to_string()
}

#[test]
fn links_to_leaves_follow_publication() {
    let published = Uuid::from_u128(10);
    let private = Uuid::from_u128(11);
    let corrupt = Uuid::from_u128(12);
    let mut r = resources();
    r.pages.insert(published, OTHER_PAGE_URL.into());
    r.pages.insert(
        corrupt,
        "https://pages.pinkha.app/not a page id\"><script>".into(),
    );
    r.titles.insert(published, "Publiée".into());
    r.titles.insert(private, "Titre privé".into());
    let link = |id: Uuid| InlineStyle::Link(format!("pinkha://leaf/{id}"));
    let leaf = leaf_with(vec![
        block(BlockContent::Text(vec![
            InlineText {
                content: "vers une publiée".into(),
                styles: vec![link(published)],
            },
            InlineText {
                content: " et une privée".into(),
                styles: vec![link(private)],
            },
            InlineText {
                content: " et une abîmée".into(),
                styles: vec![link(corrupt)],
            },
        ])),
        block(BlockContent::Leaf { id: published }),
        block(BlockContent::Leaf { id: private }),
        block(BlockContent::Leaf {
            id: Uuid::from_u128(99),
        }),
        block(BlockContent::Embed {
            url: format!("pinkha://leaf/{private}"),
        }),
        block(BlockContent::Embed {
            url: "https://obsidian.md".into(),
        }),
        block(BlockContent::Embed {
            url: "javascript:alert(1)".into(),
        }),
    ]);
    let html = render(&leaf, &r);
    let href = OTHER_PAGE_URL;
    // Decision of 2026-12-16: an unpublished leaf leaves no trace — no
    // title, no mention, no placeholder; a title can be private.
    assert_eq!(
        body(&html),
        format!(
            "<p dir=\"auto\"><a href=\"{href}\" rel=\"noopener noreferrer\">vers une publiée</a></p>\n\
<p class=\"subpage\" dir=\"auto\"><a href=\"{href}\" rel=\"noopener noreferrer\">Publiée</a></p>\n\
<p class=\"embed\"><a href=\"https://obsidian.md\" rel=\"noopener noreferrer\">https://obsidian.md</a></p>\n\
<p class=\"embed\">javascript:alert(1)</p>\n"
        )
    );
    assert!(!html.contains("Titre privé"), "no private title anywhere");
    assert!(!html.contains("une privée"), "no mention of a private leaf");
    assert!(
        !html.contains(&private.to_string()),
        "no private id in the page"
    );
    assert!(
        !html.contains("Titre privé\""),
        "no private title in an attribute"
    );
}

#[test]
fn a_link_leads_to_its_place_only_when_the_page_has_it() {
    let mut heading = block(BlockContent::Heading {
        level: 2,
        text: vec![piece("La pâte", vec![])],
    });
    heading.id = Uuid::from_u128(1);
    let (published, private) = (Uuid::from_u128(10), Uuid::from_u128(11));
    let mut r = resources();
    r.pages.insert(published, OTHER_PAGE_URL.into());
    r.titles.insert(published, "Publiée".into());
    r.titles.insert(private, "Titre privé".into());
    let link = |text: &str, url: String| piece(text, vec![InlineStyle::Link(url)]);
    let embed = |url: String| block(BlockContent::Embed { url });
    let leaf = leaf_with(vec![
        block(BlockContent::Text(vec![
            link("ici", "#La%20p%C3%A2te".into()),
            link(" nulle part", "#Absent".into()),
            link(" secret", format!("pinkha://leaf/{private}#Plan")),
        ])),
        embed("#La%20p%C3%A2te".into()),
        embed("#Absent".into()),
        embed(format!("pinkha://leaf/{published}#Four")),
        embed(format!("pinkha://leaf/{published}#^p1")),
        embed(format!("pinkha://leaf/{private}#Plan")),
        heading,
    ]);
    let html = render(&leaf, &r);
    let href = OTHER_PAGE_URL;
    assert_eq!(
        body(&html),
        format!(
            "<p dir=\"auto\"><a href=\"#place-1\" rel=\"noopener noreferrer\">ici</a> nulle part</p>\n\
<p class=\"subpage\" dir=\"auto\"><a href=\"#place-1\" rel=\"noopener noreferrer\">La pâte</a></p>\n\
<p class=\"subpage\" dir=\"auto\"><a href=\"{href}\" rel=\"noopener noreferrer\">Publiée &gt; Four</a></p>\n\
<p class=\"subpage\" dir=\"auto\"><a href=\"{href}\" rel=\"noopener noreferrer\">Publiée</a></p>\n\
<h3 id=\"place-1\" dir=\"auto\">La pâte</h3>\n"
        )
    );
    assert!(!html.contains("Plan") && !html.contains("Titre privé"));
}

#[test]
fn a_video_is_published_as_its_name() {
    let leaf = leaf_with(vec![block(BlockContent::Video {
        file: "Balade-1f3a9c02.mov".into(),
        width: ImageWidth::Full,
    })]);
    assert_eq!(
        body(&render(&leaf, &resources())),
        "<p class=\"placeholder\" dir=\"auto\">Vidéo — Balade</p>\n"
    );
}

#[test]
fn a_pdf_is_published_as_its_name() {
    let leaf = leaf_with(vec![block(BlockContent::Pdf {
        file: "Rapport <1>-1f3a9c02.pdf".into(),
        page: None,
        height: None,
    })]);
    assert_eq!(
        body(&render(&leaf, &resources())),
        "<p class=\"placeholder\" dir=\"auto\">PDF — Rapport &lt;1&gt;</p>\n"
    );
}

#[test]
fn books_and_breadcrumbs_and_raw_blocks() {
    let leaf = leaf_with(vec![
        block(BlockContent::Breadcrumb),
        block(BlockContent::Book {
            id: Uuid::from_u128(5),
        }),
        block(BlockContent::Raw {
            markdown:
                "> [!tip] a\n<details><summary>Plus</summary>caché</details><script>x</script>"
                    .into(),
        }),
    ]);
    assert_eq!(
        body(&render(&leaf, &resources())),
        "<p class=\"placeholder\">Un livre (base de données) n’est pas publié sur le web.</p>\n\
<div class=\"raw\" dir=\"auto\">&gt; [!tip] a\n<details><summary>Plus</summary>caché</details>&lt;script&gt;x&lt;/script&gt;</div>\n"
    );
}

#[test]
fn a_quote_holds_its_blocks_and_a_list_its_first_number() {
    let mut item = block(BlockContent::NumberedListItem(run("cinq", vec![])));
    item.list_start = Some(5);
    let mut quote = block(BlockContent::Quote {
        icon: None,
        text: vec![],
    });
    quote.children = vec![
        item,
        block(BlockContent::NumberedListItem(run("six", vec![]))),
    ];
    let mut callout = block(BlockContent::Quote {
        icon: Some("💡".into()),
        text: run("Texte", vec![]),
    });
    callout.children = vec![block(BlockContent::Divider)];
    let html = render(&leaf_with(vec![quote, callout]), &resources());
    assert_eq!(
        body(&html),
        "<blockquote dir=\"auto\">\n<ol start=\"5\">\n<li dir=\"auto\">cinq</li>\n<li dir=\"auto\">six</li>\n</ol>\n</blockquote>\n\
<div class=\"callout\" dir=\"auto\"><span class=\"callout-icon\" aria-hidden=\"true\">💡</span><div class=\"callout-text\"><p>Texte</p>\n<hr>\n</div></div>\n"
    );
}

/// A page loads nothing from elsewhere: whoever reads it would be seen by the
/// site the picture is on.
#[test]
fn a_picture_on_the_web_is_a_link_to_it() {
    let leaf = leaf_with(vec![
        block(BlockContent::Image {
            file: "https://e.org/a.png".into(),
            caption: run("Un chat", vec![]),
            width: ImageWidth::Full,
        }),
        block(BlockContent::Text(run(
            "badge",
            vec![InlineStyle::Image("https://e.org/b.svg".into())],
        ))),
    ]);
    let html = render(&leaf, &resources());
    assert!(!html.contains("<img"), "nothing is fetched");
    assert_eq!(
        body(&html),
        "<p class=\"embed\"><a href=\"https://e.org/a.png\" rel=\"noopener noreferrer\">Un chat</a></p>\n\
<p dir=\"auto\"><a href=\"https://e.org/b.svg\" rel=\"noopener noreferrer\">badge</a></p>\n"
    );
}

/// Numbered by the order of their marks, wherever the notes are written, and
/// each mark leads to its note.
/// It folds with `<details>`: a page has no script.
#[test]
fn a_callout_has_its_title_and_folds_without_a_script() {
    let callout = |kind: &str, title: Vec<InlineText>, fold| Block {
        children: vec![block(BlockContent::Text(run("dedans", vec![])))],
        ..block(BlockContent::Callout {
            kind: kind.into(),
            title,
            fold,
        })
    };
    let leaf = leaf_with(vec![
        callout("warning", run("Attention", vec![]), CalloutFold::Closed),
        callout("faq", vec![], CalloutFold::Fixed),
    ]);
    assert_eq!(
        body(&render(&leaf, &resources())),
        "<details class=\"panel panel-orange\" dir=\"auto\">\n<summary class=\"panel-title\">\
<span aria-hidden=\"true\">⚠️</span> Attention</summary>\n<p dir=\"auto\">dedans</p>\n</details>\n\
<div class=\"panel panel-orange\" dir=\"auto\">\n<p class=\"panel-title\">\
<span aria-hidden=\"true\">❓</span> Faq</p>\n<p dir=\"auto\">dedans</p>\n</div>\n"
    );
}

/// The band is the only colour: the text on it is the strongest there is.
#[test]
fn a_highlight_is_a_mark_with_its_colour() {
    let leaf = leaf_with(vec![block(BlockContent::Text(vec![
        InlineText {
            content: "lu".into(),
            styles: vec![InlineStyle::Highlight(String::new()), InlineStyle::Bold],
        },
        InlineText {
            content: "fait".into(),
            styles: vec![InlineStyle::Highlight("green".into())],
        },
    ]))]);
    assert_eq!(
        body(&render(&leaf, &resources())),
        "<p dir=\"auto\"><mark class=\"m-yellow\"><strong>lu</strong></mark>\
<mark class=\"m-green\">fait</mark></p>\n"
    );
}

fn piece(content: &str, styles: Vec<InlineStyle>) -> InlineText {
    InlineText {
        content: content.into(),
        styles,
    }
}

/// Whatever holds a comment, a page says nothing of it.
#[test]
fn a_page_never_shows_a_comment() {
    let comment = || piece("SECRET", vec![InlineStyle::Comment]);
    let table = Table::new(
        vec![ColumnAlignment::Natural],
        vec![
            vec![vec![piece("a", vec![]), comment()]],
            vec![vec![comment()]],
        ],
    );
    let mut hidden = block(BlockContent::Comment {
        text: "SECRET".into(),
    });
    hidden.children = vec![block(BlockContent::Text(vec![piece("Under it", vec![])]))];
    let mut leaf = leaf_with(vec![
        block(BlockContent::Text(vec![
            piece("Before ", vec![]),
            comment(),
        ])),
        hidden,
        block(BlockContent::Heading {
            text: vec![piece("Title", vec![]), comment()],
            level: 1,
        }),
        block(BlockContent::Todo {
            text: vec![comment(), piece("task", vec![])],
            done: false,
        }),
        block(BlockContent::Callout {
            kind: "note".into(),
            title: vec![comment()],
            fold: CalloutFold::Fixed,
        }),
        block(BlockContent::Image {
            file: "photo.png".into(),
            caption: vec![piece("Sunset", vec![]), comment()],
            width: ImageWidth::Full,
        }),
        block(BlockContent::Footnote {
            label: "1".into(),
            text: vec![piece("note", vec![]), comment()],
        }),
        block(BlockContent::Table(table)),
        block(BlockContent::Raw {
            markdown: "<div>%%SECRET%% <!-- SECRET --></div>".into(),
        }),
        block(BlockContent::Raw {
            markdown: "%%SECRET\n\nSECRET".into(),
        }),
        block(BlockContent::Text(vec![
            piece("%%SECRET%%", vec![InlineStyle::Raw]),
            piece("after", vec![]),
        ])),
    ]);
    leaf.title = vec![piece("Page", vec![]), comment()];
    let html = render(&leaf, &resources());
    assert!(!html.contains("SECRET"), "{html}");
    assert!(html.contains("Under it"), "only the comment goes");
}

/// A note in the text is a footnote like any other, numbered with them.
#[test]
fn a_note_in_the_text_is_a_footnote() {
    let leaf = leaf_with(vec![block(BlockContent::Text(vec![
        piece("Word", vec![]),
        piece("see ", vec![InlineStyle::Note]),
        piece("this", vec![InlineStyle::Note, InlineStyle::Bold]),
        piece(".", vec![]),
    ]))]);
    let html = render(&leaf, &resources());
    assert!(
        body(&html)
            .contains("Word<sup><a href=\"#note-1\" rel=\"noopener noreferrer\">1</a></sup>."),
        "{html}"
    );
    assert!(
        body(&html).contains("see <strong>this</strong></li>"),
        "{html}"
    );
}

#[test]
fn a_task_shows_its_state() {
    let task = |state: char| {
        let mut task = block(BlockContent::Todo {
            text: vec![piece("t", vec![])],
            done: false,
        });
        assert!(task.set_task_state(state));
        task
    };
    let html = render(
        &leaf_with("/-<x ".chars().map(task).collect()),
        &resources(),
    );
    for (label, shown) in [
        ("En cours", "/"),
        ("Annulé", "–"),
        ("&lt;", "&lt;"),
        ("Fait", "✓"),
        ("À faire", ""),
    ] {
        let part = format!("aria-label=\"{label}\">{shown}</span>");
        assert!(html.contains(&part), "{part}\n{html}");
    }
}

/// A picture for each scheme, the words in its place, the source under it.
/// What could not be drawn, or was drawn as anything but a PNG, is its source.
#[test]
fn a_diagram_is_a_picture_with_its_source() {
    let source = "graph TD; A[\"<b>\"] --> B";
    let leaf = leaf_with(vec![block(BlockContent::Code {
        language: "mermaid".into(),
        text: source.into(),
    })]);
    let as_code = "<pre dir=\"ltr\"><code class=\"language-mermaid\">graph TD; A[\"&lt;b&gt;\"] --&gt; B</code></pre>";
    assert_eq!(body(&render(&leaf, &resources())), format!("{as_code}\n"));

    let mut drawn = resources();
    let picture = |bytes: Vec<u8>| DiagramPicture {
        bytes,
        width: 400,
        height: 300,
        words: "\"<b>\", B".into(),
    };
    let png = gradient_png(8, 6, [0, 0, 0], [255, 255, 255]);
    drawn.diagrams.insert(source.into(), picture(png));
    let page =
        render_page(&leaf, &drawn.context(PAGE_ID, Language::French, None)).expect("renders");
    audit(&page.html, PAGE_ID).unwrap_or_else(|e| panic!("{e}\n{}", page.html));
    assert_eq!(page.assets.len(), 1, "the same picture is sent once");
    let html = body(&page.html);
    let name = &page.assets[0].name;
    for part in [
        format!("<source media=\"(prefers-color-scheme: dark)\" srcset=\"/{PAGE_ID}/{name}\">"),
        format!("<img style=\"max-width:max(100%,300px)\" src=\"/{PAGE_ID}/{name}\""),
        "alt=\"Diagramme: &quot;&lt;b&gt;&quot;, B\" width=\"400\" height=\"300\"".into(),
        "<summary>Source du diagramme</summary>".into(),
    ] {
        assert!(html.contains(&part), "{part}\n{html}");
    }

    let mut svg = resources();
    svg.diagrams
        .insert(source.into(), picture(b"<svg onload='x'/>".to_vec()));
    assert!(!render(&leaf, &svg).contains("onload"));
}

/// Typeset by the browser itself; what it could not be given shows its source.
#[test]
fn formulas_are_mathml_or_their_source() {
    let math = |tex: &str| InlineText {
        content: tex.into(),
        styles: vec![InlineStyle::Math],
    };
    let mut text = run("Soit \u{FDD0}", vec![]);
    text.extend([math("x^2"), math("\\oups{")]);
    let leaf = leaf_with(vec![
        block(BlockContent::Text(text)),
        block(BlockContent::Math {
            tex: "\\frac{1}{2}".into(),
        }),
    ]);
    assert_eq!(
        body(&render(&leaf, &resources())),
        "<p dir=\"auto\">Soit <math><msup><mi>x</mi><mn>2</mn></msup></math><code>$\\oups{$</code></p>\n\
<div class=\"formula\" role=\"region\" aria-label=\"Formule\" tabindex=\"0\">\
<math display=\"block\"><mfrac><mn>1</mn><mn>2</mn></mfrac></math></div>\n"
    );
}

/// Source HTML that opens a tag before a formula cannot take it in.
#[test]
fn a_formula_never_lands_in_a_tag() {
    let raw = |source: &str| InlineText {
        content: source.into(),
        styles: vec![InlineStyle::Raw],
    };
    let leaf = leaf_with(vec![block(BlockContent::Text(vec![
        raw("<span title=\""),
        InlineText {
            content: "x".into(),
            styles: vec![InlineStyle::Math],
        },
        raw("\">y</span>"),
    ]))]);
    let html = render(&leaf, &resources());
    assert_eq!(audit(&html, PAGE_ID), Ok(()));
    assert!(!body(&html).contains("<math"), "{}", body(&html));
}

#[test]
fn footnotes_gather_at_the_end_in_the_order_of_their_marks() {
    let mark = |label: &str| InlineText {
        content: label.into(),
        styles: vec![InlineStyle::Footnote(label.into())],
    };
    let note = |label: &str, words: &str| {
        block(BlockContent::Footnote {
            label: label.into(),
            text: run(words, vec![]),
        })
    };
    let mut text = run("un", vec![]);
    text.extend([mark("Source"), mark("2")]);
    let leaf = leaf_with(vec![
        note("2", "deux"),
        note("oubliée", "sans marque"),
        note("source", "la source"),
        block(BlockContent::Text(text)),
    ]);
    assert_eq!(
        body(&render(&leaf, &resources())),
        "<p dir=\"auto\">un<sup><a href=\"#note-1\" rel=\"noopener noreferrer\">1</a></sup><sup><a href=\"#note-2\" rel=\"noopener noreferrer\">2</a></sup></p>\n\
<section class=\"footnotes\">\n<hr>\n<ol>\n<li id=\"note-1\" dir=\"auto\">la source</li>\n\
<li id=\"note-2\" dir=\"auto\">deux</li>\n<li id=\"note-3\" dir=\"auto\">sans marque</li>\n</ol>\n</section>\n"
    );
}

#[test]
fn a_table_scrolls_in_its_own_frame() {
    let cell = |s: &str| run(s, vec![]);
    let table = |header: &[&str], rows: &[&[&str]]| {
        let all = std::iter::once(header).chain(rows.iter().copied());
        block(BlockContent::Table(Table::new(
            vec![ColumnAlignment::Natural, ColumnAlignment::Right],
            all.map(|row| row.iter().map(|c| cell(c)).collect())
                .collect(),
        )))
    };
    let leaf = leaf_with(vec![
        table(&["Nom", "Prix"], &[&["<b>", "3"]]),
        table(&["", ""], &[&["a", "b"]]),
    ]);
    let frame = "<div class=\"table\" dir=\"auto\" role=\"region\" aria-label=\"Tableau\" tabindex=\"0\"><table>\n";
    assert_eq!(
        body(&render(&leaf, &resources())),
        format!(
            "{frame}<thead><tr><th>Nom</th><th class=\"right\">Prix</th></tr>\n</thead>\n\
<tbody>\n<tr><td>&lt;b&gt;</td><td class=\"right\">3</td></tr>\n</tbody>\n</table></div>\n\
{frame}<tbody>\n<tr><td>a</td><td class=\"right\">b</td></tr>\n</tbody>\n</table></div>\n"
        )
    );
}

#[test]
fn block_colour_background_direction_and_children() {
    let mut parent = block(BlockContent::Text(run("parent", vec![])));
    parent.color = Some("rouge".into());
    parent.background_color = Some("yellow".into());
    parent.text_direction = Some("rtl".into());
    let mut child = block(BlockContent::Text(run("enfant", vec![])));
    child.color = Some("teal\" onclick=\"x".into());
    parent.children.push(child);
    let html = render(&leaf_with(vec![parent]), &resources());
    assert_eq!(
        body(&html),
        "<p class=\"c-red bg-yellow\" dir=\"rtl\">parent</p>\n<div class=\"children\">\n<p dir=\"auto\">enfant</p>\n</div>\n"
    );

    let mut leaf = leaf_with(vec![block(BlockContent::Text(run("x", vec![])))]);
    leaf.text_direction = Some("rtl".into());
    let html = render(&leaf, &resources());
    assert!(html.contains("<main dir=\"rtl\">"));
    assert!(
        body(&html).starts_with("<p>x</p>"),
        "blocks inherit the leaf's direction"
    );
}

// ── Inline styles ────────────────────────────────────────────────────────────

#[test]
fn every_inline_style() {
    let leaf = leaf_with(vec![block(BlockContent::Text(vec![
        InlineText {
            content: "g".into(),
            styles: vec![InlineStyle::Bold],
        },
        InlineText {
            content: "i".into(),
            styles: vec![InlineStyle::Italic],
        },
        InlineText {
            content: "s".into(),
            styles: vec![InlineStyle::Underline],
        },
        InlineText {
            content: "b".into(),
            styles: vec![InlineStyle::Strikethrough],
        },
        InlineText {
            content: "c".into(),
            styles: vec![InlineStyle::Color("violet".into())],
        },
        InlineText {
            content: "?".into(),
            styles: vec![InlineStyle::Color("teal".into())],
        },
        InlineText {
            content: "l".into(),
            styles: vec![InlineStyle::Link("https://a.example/?x=1&y=2".into())],
        },
        InlineText {
            content: "x".into(),
            styles: vec![InlineStyle::Link("javascript:alert(1)".into())],
        },
        InlineText {
            content: "tout".into(),
            styles: vec![
                InlineStyle::Underline,
                InlineStyle::Link("mailto:a@b.c".into()),
                InlineStyle::Italic,
                InlineStyle::Color("blue".into()),
                InlineStyle::Bold,
                InlineStyle::Strikethrough,
            ],
        },
        InlineText {
            content: "<span style=\"font-weight: bold; position: fixed\">".into(),
            styles: vec![InlineStyle::Raw],
        },
        InlineText {
            content: "brut".into(),
            styles: vec![],
        },
        InlineText {
            content: "</span>".into(),
            styles: vec![InlineStyle::Raw],
        },
        InlineText {
            content: " #tag &copy; <u>".into(),
            styles: vec![InlineStyle::Raw],
        },
    ]))]);
    assert_eq!(
        body(&render(&leaf, &resources())),
        "<p dir=\"auto\"><strong>g</strong><em>i</em><u>s</u><s>b</s><span class=\"c-purple\">c</span>?\
<a href=\"https://a.example/?x=1&amp;y=2\" rel=\"noopener noreferrer\">l</a>x\
<a href=\"mailto:a@b.c\" rel=\"noopener noreferrer\"><span class=\"c-blue\"><strong><em><u><s>tout</s></u></em></strong></span></a>\
<span style=\"font-weight: bold\">brut</span> #tag &copy; &lt;u&gt;</p>\n"
    );
}

#[test]
fn the_title_cover_and_icon() {
    let mut leaf = leaf_with(vec![]);
    leaf.title = run("Titre <i>", vec![InlineStyle::Italic]);
    leaf.cover = Some("photo.png".into());
    leaf.icon = Some("🧪".into());
    let r = resources();
    let html = render(&leaf, &r);
    assert!(html.contains("<title>Titre &lt;i&gt;</title>"));
    assert!(html.contains("<h1 class=\"title\" dir=\"auto\"><em>Titre &lt;i&gt;</em></h1>"));
    assert!(html.contains("<img class=\"cover\" src=\""));
    assert!(html.contains("<div class=\"icon\" aria-hidden=\"true\">🧪</div>"));

    for (icon, shown) in [
        ("sf:book.fill", false),
        ("https://x/y.png", false),
        ("cover.clay", false),
        ("pixel.gif", true),
    ] {
        leaf.icon = Some(icon.into());
        let html = render(&leaf, &r);
        assert_eq!(html.contains("class=\"icon"), shown, "{icon}");
    }
    leaf.cover = Some("https://images.example/x.jpg".into());
    leaf.icon = None;
    leaf.title = vec![];
    let page = render_page(
        &leaf,
        &r.context(PAGE_ID, Language::English, Some("Mon site")),
    )
    .expect("page");
    assert!(page.assets.is_empty(), "a remote cover is not fetched");
    assert!(page.html.contains("<html lang=\"en\">"));
    assert!(page.html.contains("<title>Untitled — Mon site</title>"));
    assert!(
        page.html
            .contains("<footer><p>Mon site · Published with Pinkha</p></footer>")
    );
}

#[test]
fn reader_settings_and_theme_reach_the_stylesheet() {
    let mut leaf = leaf_with(vec![]);
    leaf.theme = Some("calme".into());
    leaf.reader_settings = Some(ReaderSettings {
        font_scale: 1.2,
        font_family: Some("Georgia".into()),
        justify: true,
        custom_layout_enabled: true,
        line_spacing: 1.5,
        paragraph_spacing: 1.0,
        ..ReaderSettings::default()
    });
    let html = render(&leaf, &resources());
    assert!(html.contains("--page:#f1e2c9"), "Calme's paper in light");
    assert!(html.contains("--page:#423b30"), "and its dark variant");
    assert!(html.contains("font-family:Georgia"));
    assert!(html.contains("font-size:1.35rem"));
    assert!(html.contains("line-height:1.8"));
    assert!(html.contains("--gap:1em"));
    assert!(html.contains("text-align:justify"));
}

// ── The XSS corpus ───────────────────────────────────────────────────────────

const XSS: [&str; 40] = [
    "<script>alert(1)</script>",
    "<SCRIPT SRC=//evil.example/x.js></SCRIPT>",
    "<img src=x onerror=alert(1)>",
    "<svg onload=alert(1)>",
    "<svg><script>alert(1)</script></svg>",
    "<math><mi xlink:href=\"javascript:alert(1)\">x</mi></math>",
    "<a href=\"javascript:alert(1)\">x</a>",
    "<a href=\"JaVaScRiPt:alert(1)\">x</a>",
    "<a href=\" javascript:alert(1)\">x</a>",
    "<a href=\"java\tscript:alert(1)\">x</a>",
    "<a href=\"jav&#x09;ascript:alert(1)\">x</a>",
    "<a href=\"&#106;avascript:alert(1)\">x</a>",
    "<a href=\"data:text/html;base64,PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==\">x</a>",
    "<a href=\"vbscript:msgbox(1)\">x</a>",
    "<a href=\"//evil.example\">x</a>",
    "<a href=https://ok.example onmouseover=alert(1)>ok</a>",
    "<span style=\"background-color:url(javascript:alert(1))\">x</span>",
    "<span style=\"color:expression(alert(1))\">x</span>",
    "<span style=\"color: red; background-image: url(https://evil.example/x)\">x</span>",
    "<span style=\"color:\\65xpression(alert(1))\">x</span>",
    "<span style='color:red;/*</span><script>alert(1)</script>*/'>x</span>",
    "<div style=\"width: expression(alert(1))\">x</div>",
    "<iframe src=\"https://evil.example\"></iframe>",
    "<form action=\"https://evil.example\"><input name=p></form>",
    "<button formaction=javascript:alert(1)>x</button>",
    "<object data=\"x.swf\"></object><embed src=x.swf>",
    "<link rel=stylesheet href=//evil.example/x.css>",
    "<base href=\"https://evil.example/\">",
    "<meta http-equiv=\"refresh\" content=\"0;url=javascript:alert(1)\">",
    "<style>@import 'https://evil.example/x.css';</style>",
    "<details open ontoggle=alert(1)>x</details>",
    "<noscript><p title=\"</noscript><img src=x onerror=alert(1)>\"></noscript>",
    "<textarea><img src=x onerror=alert(1)></textarea>",
    "<!--<img src=x onerror=alert(1)>-->",
    "<scr<script>ipt>alert(1)</scr</script>ipt>",
    "\"><script>alert(1)</script>",
    "<p><svg><style><img src=x onerror=alert(1)></style></svg></p>",
    "<x onclick=alert(1)>x</x>",
    "<span  style  =  'color:red'  onclick = 'alert(1)' >x</span>",
    "<img src=\"data:image/svg+xml,<svg onload=alert(1)>\">",
];

#[test]
fn nothing_executable_survives_the_xss_corpus() {
    let r = resources();
    for attack in XSS {
        let leaf = leaf_with(vec![
            block(BlockContent::Text(vec![
                InlineText {
                    content: "avant ".into(),
                    styles: vec![],
                },
                InlineText {
                    content: attack.into(),
                    styles: vec![InlineStyle::Raw],
                },
                InlineText {
                    content: attack.into(),
                    styles: vec![InlineStyle::Bold],
                },
            ])),
            block(BlockContent::Raw {
                markdown: attack.into(),
            }),
            block(BlockContent::Code {
                language: attack.into(),
                text: attack.into(),
            }),
            block(BlockContent::Embed { url: attack.into() }),
            block(BlockContent::Quote {
                icon: Some(attack.into()),
                text: run(attack, vec![InlineStyle::Link(attack.into())]),
            }),
        ]);
        let mut leaf = leaf;
        leaf.title = run(attack, vec![InlineStyle::Raw]);
        leaf.icon = Some(attack.into());
        let page = render_page(&leaf, &r.context(PAGE_ID, Language::French, Some(attack)))
            .expect("renders");
        audit(&page.html, PAGE_ID).unwrap_or_else(|e| panic!("{attack}: {e}"));
        let lower = page.html.to_ascii_lowercase();
        for tag in [
            "<script",
            "<svg",
            "<math",
            "<iframe",
            "<form",
            "<input",
            "<object",
            "<embed",
            "<link",
            "<base",
            "<textarea",
            "<noscript",
            "<button",
        ] {
            assert!(!lower.contains(tag), "{attack}: {tag} survived");
        }
        assert!(
            page.assets.is_empty(),
            "{attack}: no image could be smuggled in"
        );
    }
}

// ── The golden sample ────────────────────────────────────────────────────────

/// `Tous les blocs.md` as the app would publish it: its sub-page published,
/// every other leaf not, the sample image as a real PNG.
fn sample_page() -> (Leaf, PageResources) {
    let vault = SampleVault::load();
    let parsed = vault.parse("Tous les blocs.md", &PARIS);
    let mut r = PageResources::default();
    let image = gradient_png(48, 27, [224, 173, 126], [92, 50, 26]);
    let mut files = Vec::new();
    collect_images(&parsed.leaf.blocks, &mut files);
    files.extend(parsed.leaf.cover.clone());
    for file in files {
        r.images.insert(file, image.clone());
    }
    for file in &vault.files {
        r.titles.insert(file.id, file.stem.clone());
    }
    let subpage = vault.file("Tous les blocs/Une sous-page.md").id;
    r.pages.insert(subpage, OTHER_PAGE_URL.into());
    r.passages
        .insert(vault_support::VERSE_REFERENCE.into(), vault.passage.clone());
    (parsed.leaf, r)
}

fn collect_images(blocks: &[Block], out: &mut Vec<String>) {
    for b in blocks {
        if let BlockContent::Image { file, .. } = &b.content {
            out.push(file.clone());
        }
        collect_images(&b.children, out);
    }
}

#[test]
fn the_sample_with_every_block_matches_its_golden_page() {
    let (leaf, r) = sample_page();
    let page = render_page(&leaf, &r.context(PAGE_ID, Language::French, None)).expect("page");
    audit(&page.html, PAGE_ID).unwrap_or_else(|e| panic!("{e}"));
    let golden = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/pages/tous-les-blocs.html");
    if std::env::var_os("PINKHA_UPDATE_GOLDEN").is_some() {
        std::fs::create_dir_all(golden.parent().expect("folder")).expect("mkdir");
        std::fs::write(&golden, &page.html).expect("write golden");
    }
    let expected = std::fs::read_to_string(&golden)
        .expect("golden page (PINKHA_UPDATE_GOLDEN=1 cargo test --test integration_page_render)");
    assert_eq!(
        page.html, expected,
        "the page changed: review, then regenerate the golden file"
    );
    assert_eq!(page.assets.len(), 1, "cover and image are the same picture");
    for kind in [
        "<h2",
        "<h3",
        "<h4",
        "<ul>",
        "<ol>",
        "class=\"todo\"",
        "<blockquote",
        "class=\"callout\"",
        "<pre",
        "<hr>",
        "c-red bg-yellow",
        "class=\"subpage\"",
        "class=\"embed\"",
        "class=\"image",
        "class=\"verse\"",
        "class=\"placeholder\"",
        "c-purple",
        "<u>",
        "<s>",
    ] {
        assert!(page.html.contains(kind), "the sample shows {kind}");
    }
}

// ── Arbitrary leaves ─────────────────────────────────────────────────────────

const FRAGMENTS: [&str; 16] = [
    "<span style=\"color: var(--color-red)\">",
    "</span>",
    "<u>",
    "</u>",
    "<script>",
    "\" onload=\"x",
    "javascript:alert(1)",
    "&amp;",
    "&#x3C;",
    "<br>",
    "<a href=\"https://ok.example\">",
    "</a>",
    "בְּרֵאשִׁית",
    "<!--",
    "]]>",
    "\u{0}\u{7}\u{FEFF}",
];

fn arbitrary_text() -> impl Strategy<Value = String> {
    prop_oneof![
        ".{0,12}",
        prop::sample::select(FRAGMENTS.to_vec()).prop_map(str::to_string),
        prop::collection::vec(prop::sample::select(FRAGMENTS.to_vec()), 1..4)
            .prop_map(|parts| parts.concat()),
    ]
}

fn arbitrary_url() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("https://example.org/a?b=1&c=2".to_string()),
        Just("mailto:a@b.c".to_string()),
        Just(format!("pinkha://leaf/{}", Uuid::from_u128(10))),
        Just(format!("pinkha://leaf/{}", Uuid::from_u128(11))),
        Just(format!("pinkha://leaf/{}#A", Uuid::from_u128(11))),
        Just("#\"><script>".to_string()),
        Just("javascript:alert(1)".to_string()),
        arbitrary_text(),
    ]
}

fn arbitrary_style() -> impl Strategy<Value = InlineStyle> {
    prop_oneof![
        Just(InlineStyle::Bold),
        Just(InlineStyle::Italic),
        Just(InlineStyle::Underline),
        Just(InlineStyle::Strikethrough),
        Just(InlineStyle::Raw),
        arbitrary_url().prop_map(InlineStyle::Link),
        prop_oneof![
            Just("red".to_string()),
            Just("gris".to_string()),
            arbitrary_text()
        ]
        .prop_map(InlineStyle::Color),
    ]
}

fn arbitrary_runs() -> impl Strategy<Value = Vec<InlineText>> {
    prop::collection::vec(
        (
            arbitrary_text(),
            prop::collection::vec(arbitrary_style(), 0..3),
        )
            .prop_map(|(content, styles)| InlineText { content, styles }),
        0..4,
    )
}

fn arbitrary_content() -> impl Strategy<Value = BlockContent> {
    prop_oneof![
        arbitrary_runs().prop_map(BlockContent::Text),
        (arbitrary_runs(), 0u8..6).prop_map(|(text, level)| BlockContent::Heading { text, level }),
        (prop::option::of(arbitrary_text()), arbitrary_runs())
            .prop_map(|(icon, text)| BlockContent::Quote { icon, text }),
        Just(BlockContent::Divider),
        (arbitrary_runs(), any::<bool>())
            .prop_map(|(text, done)| BlockContent::Todo { text, done }),
        Just(BlockContent::Breadcrumb),
        Just(BlockContent::Book {
            id: Uuid::from_u128(3)
        }),
        arbitrary_runs().prop_map(BlockContent::BulletedListItem),
        arbitrary_runs().prop_map(BlockContent::NumberedListItem),
        (arbitrary_text(), arbitrary_text())
            .prop_map(|(language, text)| BlockContent::Code { language, text }),
        prop::sample::select(vec![10u128, 11, 12]).prop_map(|n| BlockContent::Leaf {
            id: Uuid::from_u128(n)
        }),
        arbitrary_url().prop_map(|url| BlockContent::Embed { url }),
        (
            prop::sample::select(vec!["photo.png", "pixel.gif"]),
            arbitrary_runs(),
            prop::sample::select(vec![
                ImageWidth::Small,
                ImageWidth::Medium,
                ImageWidth::Full,
                ImageWidth::Pixels(300)
            ]),
        )
            .prop_map(|(file, caption, width)| BlockContent::Image {
                file: file.to_string(),
                caption,
                width,
            }),
        (
            prop_oneof![
                Just("bereshit/bereshit-1?v=1-2".to_string()),
                arbitrary_text()
            ],
            any::<bool>()
        )
            .prop_map(|(reference, has)| BlockContent::Verse {
                reference,
                passage: has.then(passage),
            }),
        arbitrary_text().prop_map(|markdown| BlockContent::Raw { markdown }),
    ]
}

fn arbitrary_block() -> impl Strategy<Value = Block> {
    let leaf_block = (
        arbitrary_content(),
        prop::option::of(prop_oneof![Just("blue".to_string()), arbitrary_text()]),
        prop::option::of(prop_oneof![Just("yellow".to_string()), arbitrary_text()]),
        prop::option::of(prop_oneof![Just("rtl".to_string()), arbitrary_text()]),
    )
        .prop_map(|(content, color, background_color, text_direction)| Block {
            task_mark: None,
            id: Uuid::nil(),
            content,
            children: vec![],
            color,
            background_color,
            text_direction,
            list_start: None,
        });
    leaf_block.prop_recursive(2, 12, 3, |inner| {
        (arbitrary_content(), prop::collection::vec(inner, 0..3)).prop_map(|(content, children)| {
            let mut b = block(content);
            b.children = children;
            b
        })
    })
}

fn arbitrary_leaf() -> impl Strategy<Value = Leaf> {
    (
        arbitrary_runs(),
        prop::collection::vec(arbitrary_block(), 0..8),
        prop::option::of(prop_oneof![
            Just("🌿".to_string()),
            Just("sf:leaf".to_string()),
            arbitrary_text()
        ]),
        prop::option::of(prop_oneof![
            Just("photo.png".to_string()),
            Just("cover.clay".to_string())
        ]),
        prop::option::of(prop_oneof![
            Just("calme".to_string()),
            Just("tranquille".to_string()),
            arbitrary_text()
        ]),
        prop::option::of((
            any::<f32>(),
            any::<f64>(),
            any::<f64>(),
            any::<bool>(),
            any::<bool>(),
        )),
        prop::option::of(prop_oneof![Just("rtl".to_string()), arbitrary_text()]),
    )
        .prop_map(|(title, blocks, icon, cover, theme, settings, direction)| {
            let mut leaf = leaf_with(blocks);
            leaf.title = title;
            leaf.icon = icon;
            leaf.cover = cover;
            leaf.theme = theme;
            leaf.text_direction = direction;
            leaf.reader_settings =
                settings.map(|(scale, line, gap, justify, custom)| ReaderSettings {
                    font_scale: scale,
                    line_spacing: line,
                    paragraph_spacing: gap,
                    justify,
                    custom_layout_enabled: custom,
                    ..ReaderSettings::default()
                });
            leaf
        })
}

fn arbitrary_resources() -> PageResources {
    let mut r = resources();
    r.pages.insert(Uuid::from_u128(10), OTHER_PAGE_URL.into());
    r.pages
        .insert(Uuid::from_u128(12), "https://x/<bad>".into());
    r.titles.insert(Uuid::from_u128(10), "Publiée".into());
    r.titles
        .insert(Uuid::from_u128(11), "\"><script>alert(1)</script>".into());
    r
}

/// TeX, well formed or not, and what someone could hope to slip in it.
fn arbitrary_tex() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "x",
        "^",
        "_",
        "{",
        "}",
        "\\frac",
        "\\sqrt",
        "[3]",
        "\\text{<b>\"x\"}",
        "\\begin{matrix}",
        "\\end{matrix}",
        "&",
        "\\\\",
        "\\left(",
        "\\right)",
        "\\href{javascript:x}{y}",
        "\\color{red}",
        "\\label{a}",
        "\\ref{a}",
        "\\tag{1}",
        "\\begin{align}",
        "\\end{align}",
        "<",
        ">",
        "'",
        "\"",
        "\\cancel{x}",
        "\\boxed{x}",
        "\\vec x",
        "é",
        "\\newcommand{\\a}{\\a\\a}",
        "\\a",
        "\\def",
        "%",
        "#",
        "\\hline",
        "\\overbrace{a}^{b}",
        "\\mathbb R",
        "\\char",
        "\\operatorname{f}",
        "\\hspace{1em}",
        "\\style{a}{b}",
        "\0",
    ]);
    prop::collection::vec(piece, 0..12).prop_map(|parts| parts.concat())
}

proptest! {
    #![proptest_config(vault_support::proptest_ci::config(256))]

    #[test]
    fn no_formula_breaks_the_page(tex in arbitrary_tex()) {
        let inline = InlineText { content: tex.clone(), styles: vec![InlineStyle::Math] };
        let leaf = leaf_with(vec![
            block(BlockContent::Text(vec![inline])),
            block(BlockContent::Math { tex }),
        ]);
        let html = render(&leaf, &resources());
        prop_assert_eq!(audit(&html, PAGE_ID), Ok(()));
    }

    #[test]
    fn arbitrary_leaves_render_valid_deterministic_pages(leaf in arbitrary_leaf()) {
        let r = arbitrary_resources();
        let ctx = r.context(PAGE_ID, Language::French, None);
        let first = match render_page(&leaf, &ctx) {
            // An icon such as `a.b` names a picture, which this page lacks.
            Err(RenderError::MissingImage { .. }) => return Ok(()),
            other => other.expect("renders"),
        };
        let again = render_page(&leaf.clone(), &ctx).expect("renders again");
        prop_assert_eq!(&first, &again);
        if let Err(e) = audit(&first.html, PAGE_ID) {
            prop_assert!(false, "{}\n{}", e, first.html);
        }
        let sizes: HashMap<&str, usize> =
            first.assets.iter().map(|a| (a.name.as_str(), a.bytes.len())).collect();
        for entry in &first.manifest.assets {
            prop_assert_eq!(sizes.get(entry.name.as_str()).copied(), Some(entry.size as usize));
        }
        prop_assert_eq!(first.manifest.html.size as usize, first.html.len());
    }
}

// ── Contrast ─────────────────────────────────────────────────────────────────

/// The worst ratio of each foreground, over every theme and surface, in each
/// scheme: the table of `PAGES.md` (`cargo test --test integration_page_render
/// contrast -- --nocapture` prints it).
#[test]
fn contrast_holds_for_every_pair_and_prints_its_table() {
    use pinkha::application::page::palette::contrast_pairs;
    let pairs = contrast_pairs();
    assert!(
        pairs.len() > 1000,
        "6 themes × 2 schemes × 11 surfaces × 16 colours"
    );
    let mut worst: std::collections::BTreeMap<(String, bool, bool), (f64, String)> =
        std::collections::BTreeMap::new();
    for p in &pairs {
        assert!(
            p.ratio >= p.bar.ratio(),
            "{} {} on {}: {:.2}",
            p.theme.name(),
            p.foreground,
            p.surface,
            p.ratio
        );
        let key = (p.foreground.clone(), p.dark_scheme, p.surface == "page");
        let entry = worst.entry(key).or_insert((f64::INFINITY, String::new()));
        if p.ratio < entry.0 {
            *entry = (p.ratio, format!("{} {}", p.theme.name(), p.surface));
        }
    }
    println!("| colour | light, page | light, band | dark, page | dark, band |");
    let mut names: Vec<&String> = worst.keys().map(|(n, _, _)| n).collect();
    names.dedup();
    for name in names {
        let cell = |dark: bool, page: bool| {
            // Highlighted text is never on the page itself.
            worst
                .get(&(name.clone(), dark, page))
                .map_or("—".to_string(), |(ratio, at)| {
                    format!("{ratio:.2} ({at})")
                })
        };
        println!(
            "| {name} | {} | {} | {} | {} |",
            cell(false, true),
            cell(false, false),
            cell(true, true),
            cell(true, false)
        );
    }
    println!("\n| colour | original, light page | original, dark page |");
    for p in pairs.iter().filter(|p| {
        p.theme == pinkha::application::page::palette::Theme::Original
            && p.surface == "page"
            && !p.dark_scheme
    }) {
        let dark = pairs
            .iter()
            .find(|q| {
                q.theme == p.theme
                    && q.dark_scheme
                    && q.surface == "page"
                    && q.foreground == p.foreground
            })
            .map_or(0.0, |q| q.ratio);
        println!("| {} | {:.2} | {dark:.2} |", p.foreground, p.ratio);
    }
}

// ── On paper ─────────────────────────────────────────────────────────────────

fn on_paper(leaf: &Leaf, r: &PageResources) -> String {
    let mut context = r.context(PAGE_ID, Language::French, None);
    context.medium = Medium::Paper;
    render_page(leaf, &context).expect("renders").html
}

#[test]
fn paper_is_light_unsigned_and_waits_for_nothing() {
    let mut leaf = leaf_with(vec![block(BlockContent::Image {
        file: "été 1.png".into(),
        caption: run("La mer", vec![]),
        width: ImageWidth::Full,
    })]);
    leaf.theme = Some("night".into());
    let html = on_paper(&leaf, &resources());
    assert!(html.contains("Une feuille"));
    assert!(html.contains("La mer"));
    assert!(!html.contains("prefers-color-scheme"));
    assert!(!html.contains("<footer>"));
    assert!(!html.contains("lazy"));
    // Named even when nothing holds it: the host answers for its pictures.
    assert!(
        html.contains("src=\"/picture/%C3%A9t%C3%A9%201.png\""),
        "{html}"
    );
}

#[test]
fn paper_keeps_the_name_of_a_leaf_that_is_not_published() {
    let mut r = resources();
    let other = Uuid::from_u128(77);
    r.titles.insert(other, "Carnet".into());
    let leaf = leaf_with(vec![block(BlockContent::Leaf { id: other })]);
    assert!(!render(&leaf, &r).contains("Carnet"));
    let html = on_paper(&leaf, &r);
    assert!(html.contains("Carnet"));
    assert!(!html.contains("pinkha://"));
}
