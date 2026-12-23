//! What the page tests share: a page id, real image bytes, and an auditor
//! that reads a rendered page the way a strict browser would and refuses
//! anything the CSP of `server/terraform/pages.tf` would block — or worse,
//! anything that could run.
//!
//! The auditor is written apart from the renderer's sanitiser on purpose:
//! a mistake shared by both would pass unseen.

#![allow(dead_code)]

pub const PAGE_ID: &str = "k3v7q2mzx4a6ndt5ry2hwe7bpu";
pub const OTHER_PAGE_ID: &str = "abcdefghijklmnopqrstuvwxyz";
/// The URL `POST /pages` gave the other page: links use it as is.
pub const OTHER_PAGE_URL: &str = "https://pages.pinkha.app/abcdefghijklmnopqrstuvwxyz";

/// Tags a page may contain, document structure included.
const ALLOWED_TAGS: [&str; 91] = [
    "section",
    "html",
    "head",
    "meta",
    "title",
    "style",
    "body",
    "main",
    "header",
    "footer",
    "p",
    "div",
    "span",
    "a",
    "strong",
    "em",
    "u",
    "s",
    "b",
    "i",
    "br",
    "wbr",
    "hr",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "ul",
    "ol",
    "li",
    "blockquote",
    "pre",
    "code",
    "kbd",
    "samp",
    "var",
    "mark",
    "small",
    "sub",
    "sup",
    "del",
    "ins",
    "q",
    "cite",
    "abbr",
    "bdi",
    "bdo",
    "figure",
    "figcaption",
    "img",
    "picture",
    "source",
    "details",
    "summary",
    "table",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "td",
    "th",
    "caption",
    "dl",
    "dt",
    "dd",
    "math",
    "mrow",
    "mi",
    "mn",
    "mo",
    "mtext",
    "mspace",
    "mfrac",
    "msqrt",
    "mroot",
    "msub",
    "msup",
    "msubsup",
    "munder",
    "mover",
    "munderover",
    "mmultiscripts",
    "mprescripts",
    "mtable",
    "mtr",
    "mtd",
    "mpadded",
    "mphantom",
    "menclose",
];

const VOID_TAGS: [&str; 6] = ["meta", "br", "wbr", "hr", "img", "source"];

const ALLOWED_ATTRIBUTES: [&str; 47] = [
    "media",
    "srcset",
    "open",
    "lang",
    "charset",
    "name",
    "content",
    "class",
    "dir",
    "href",
    "rel",
    "src",
    "alt",
    "loading",
    "decoding",
    "role",
    "tabindex",
    "start",
    "id",
    "aria-label",
    "aria-hidden",
    "title",
    "style",
    "colspan",
    "rowspan",
    "start",
    "display",
    "mathvariant",
    "stretchy",
    "symmetric",
    "largeop",
    "movablelimits",
    "form",
    "lspace",
    "rspace",
    "minsize",
    "maxsize",
    "linethickness",
    "displaystyle",
    "scriptlevel",
    "width",
    "height",
    "voffset",
    "accent",
    "accentunder",
    "notation",
    "columnspan",
];

struct Tag {
    name: String,
    closing: bool,
    attributes: Vec<(String, String)>,
}

fn decode(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Reads a tag in the renderer's canonical form: `<name a="v" b="w">` or
/// `</name>`. Anything looser is a failure.
fn read_tag(html: &str, start: usize) -> Result<(Tag, usize), String> {
    let bytes = html.as_bytes();
    let mut i = start + 1;
    let closing = bytes.get(i) == Some(&b'/');
    if closing {
        i += 1;
    }
    let name_start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
        i += 1;
    }
    if i == name_start {
        return Err(format!("stray '<' at {start}: {:?}", snippet(html, start)));
    }
    let name = html[name_start..i].to_string();
    let mut attributes = Vec::new();
    loop {
        match bytes.get(i) {
            Some(b'>') => {
                return Ok((
                    Tag {
                        name,
                        closing,
                        attributes,
                    },
                    i + 1,
                ));
            }
            Some(b' ') if !closing => {
                i += 1;
                let attr_start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
                    i += 1;
                }
                let attr = html[attr_start..i].to_string();
                if attr.is_empty() || html.get(i..i + 2) != Some("=\"") {
                    return Err(format!(
                        "non-canonical attribute at {i}: {:?}",
                        snippet(html, start)
                    ));
                }
                i += 2;
                let close = html[i..]
                    .find('"')
                    .ok_or_else(|| format!("unterminated attribute: {:?}", snippet(html, start)))?;
                let value = &html[i..i + close];
                if value.contains('<') {
                    return Err(format!("'<' in an attribute: {:?}", snippet(html, start)));
                }
                attributes.push((attr, decode(value)));
                i += close + 1;
            }
            _ => {
                return Err(format!(
                    "malformed tag at {start}: {:?}",
                    snippet(html, start)
                ));
            }
        }
    }
}

fn snippet(html: &str, at: usize) -> String {
    let end = html.len().min(at + 120);
    let mut end_char = end;
    while !html.is_char_boundary(end_char) {
        end_char -= 1;
    }
    html[at..end_char].to_string()
}

fn is_safe_href(href: &str) -> bool {
    let squashed: String = href
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect::<String>()
        .to_ascii_lowercase();
    if ["javascript:", "data:", "vbscript:", "file:"]
        .iter()
        .any(|bad| squashed.contains(bad))
    {
        return false;
    }
    if href.contains('\\') || href.starts_with("//") {
        return false;
    }
    let lower = href.to_ascii_lowercase();
    lower.starts_with("https://")
        || lower.starts_with("http://")
        || lower.starts_with("mailto:")
        || (href.starts_with('/') && href[1..].starts_with(|c: char| c.is_ascii_alphanumeric()))
        || href.starts_with('#')
}

fn is_image_src(src: &str, page_id: &str) -> bool {
    let Some(name) = src.strip_prefix(&format!("/{page_id}/")) else {
        return false;
    };
    let Some((hash, extension)) = name.split_once('.') else {
        return false;
    };
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && ["jpg", "png", "gif", "webp"].contains(&extension)
}

fn check_css(css: &str) -> Result<(), String> {
    let lower = css.to_ascii_lowercase();
    for forbidden in [
        "url(",
        "@import",
        "@font-face",
        "expression",
        "behavior",
        "javascript",
        "</",
        "\\",
    ] {
        if lower.contains(forbidden) {
            return Err(format!("CSS holds {forbidden:?}: {css:?}"));
        }
    }
    Ok(())
}

/// Every check, or the first failure.
pub fn audit(html: &str, page_id: &str) -> Result<(), String> {
    let prologue = "<!doctype html>\n<html lang=\"";
    if !html.starts_with(prologue) {
        return Err("not a complete document".into());
    }
    for required in [
        "<meta charset=\"utf-8\">",
        "<meta name=\"color-scheme\" content=\"dark light\">",
        "<meta name=\"robots\" content=\"noindex\">",
        "@media (prefers-color-scheme: dark)",
    ] {
        if !html.contains(required) {
            return Err(format!("missing {required}"));
        }
    }
    if html.matches("<style>").count() != 1 || html.matches("</style>").count() != 1 {
        return Err("exactly one <style> element".into());
    }
    let mut stack: Vec<String> = Vec::new();
    let mut i = "<!doctype html>\n".len();
    let bytes = html.as_bytes();
    let mut in_body = false;
    while i < bytes.len() {
        match bytes[i] {
            b'<' => {
                let (tag, end) = read_tag(html, i)?;
                if !ALLOWED_TAGS.contains(&tag.name.as_str()) {
                    return Err(format!("tag <{}> is not allowed", tag.name));
                }
                if tag.name == "body" {
                    in_body = !tag.closing;
                }
                if in_body
                    && ["meta", "style", "title", "head", "html"].contains(&tag.name.as_str())
                {
                    return Err(format!("<{}> inside the body", tag.name));
                }
                for (name, value) in &tag.attributes {
                    if name.starts_with("on") || !ALLOWED_ATTRIBUTES.contains(&name.as_str()) {
                        return Err(format!("attribute {name} on <{}>", tag.name));
                    }
                    match name.as_str() {
                        "href" if !is_safe_href(value) => {
                            return Err(format!("unsafe href {value:?}"));
                        }
                        "src" | "srcset" if !is_image_src(value, page_id) => {
                            return Err(format!("src {value:?} is not one of the page's images"));
                        }
                        "style" => check_css(value)?,
                        _ => {}
                    }
                    if name == "href" && tag.name != "a" {
                        return Err(format!("href on <{}>", tag.name));
                    }
                }
                if tag.name == "a"
                    && !tag.closing
                    && tag.attributes.iter().any(|(n, _)| n == "href")
                    && !tag
                        .attributes
                        .iter()
                        .any(|(n, v)| n == "rel" && v == "noopener noreferrer")
                {
                    return Err("a link without rel=\"noopener noreferrer\"".into());
                }
                if tag.name == "style" && !tag.closing {
                    let close = html[end..].find("</style>").ok_or("unclosed style")?;
                    check_css(&html[end..end + close])?;
                    i = end + close;
                    stack.push("style".into());
                    continue;
                }
                if tag.closing {
                    match stack.pop() {
                        Some(open) if open == tag.name => {}
                        other => {
                            return Err(format!("</{}> closes {other:?}", tag.name));
                        }
                    }
                } else if !VOID_TAGS.contains(&tag.name.as_str()) {
                    stack.push(tag.name.clone());
                }
                i = end;
            }
            b'>' => {
                return Err(format!(
                    "stray '>' at {i}: {:?}",
                    snippet(html, i.saturating_sub(40))
                ));
            }
            _ => i += 1,
        }
    }
    if !stack.is_empty() {
        return Err(format!("unclosed {stack:?}"));
    }
    Ok(())
}

// ── Real images ──────────────────────────────────────────────────────────────

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in bytes {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

/// A real PNG, `width` × `height`, a diagonal gradient between two colours,
/// stored uncompressed (deflate "stored" blocks) so no codec is needed.
pub fn gradient_png(width: u32, height: u32, from: [u8; 3], to: [u8; 3]) -> Vec<u8> {
    let mut raw = Vec::new();
    for y in 0..height {
        raw.push(0); // filter: none
        for x in 0..width {
            let t = f64::from(x + y) / f64::from((width + height).max(2) - 2);
            for c in 0..3 {
                let v = f64::from(from[c]) * (1.0 - t) + f64::from(to[c]) * t;
                raw.push(v.round() as u8);
            }
        }
    }
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, block) in blocks.iter().enumerate() {
        zlib.push(u8::from(i + 1 == blocks.len()));
        let len = block.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &header);
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    png
}

/// The smallest GIF: one transparent pixel.
pub fn pixel_gif() -> Vec<u8> {
    b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff!\xf9\x04\x01\0\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;"
        .to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_auditor_catches_what_it_must() {
        let ok = "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"color-scheme\" content=\"dark light\"><meta name=\"robots\" content=\"noindex\"><style>@media (prefers-color-scheme: dark){}</style></head><body><p>x</p></body></html>";
        assert_eq!(audit(ok, PAGE_ID), Ok(()));
        for bad in [
            "<script>x</script>",
            "<p onclick=\"x\">x</p>",
            "<a href=\"javascript:x\" rel=\"noopener noreferrer\">x</a>",
            "<img src=\"https://evil/x.png\" alt=\"\">",
            "<p style=\"color: url(x)\">x</p>",
            "<p>x",
            "<form></form>",
            "a < b",
            "<svg></svg>",
            "<math href=\"https://e.org\"></math>",
            "<math><annotation-xml></annotation-xml></math>",
        ] {
            let page = ok.replace("<p>x</p>", bad);
            assert!(audit(&page, PAGE_ID).is_err(), "{bad}");
        }
    }
}
