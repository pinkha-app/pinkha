//! Formulas as MathML, which browsers typeset and screen readers read with no
//! script and no picture (`PAGES.md` § 5 bis).
//!
//! `math-core` turns the TeX into markup. Its output is not trusted for
//! that: every tag and attribute is read again against the lists below. A
//! formula it cannot read, or that would need more, shows its source.

use math_core::{LatexToMathML, MathCoreConfig, MathDisplay, TaggingStrategy};

use super::html::text;
use crate::domain::math::is_readable;

const TAGS: [&str; 27] = [
    "math",
    "mrow",
    "mi",
    "mn",
    "mo",
    "ms",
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
    "mstyle",
    "menclose",
    "span",
];

const ATTRIBUTES: [&str; 27] = [
    "display",
    "mathvariant",
    "stretchy",
    "symmetric",
    "largeop",
    "movablelimits",
    "form",
    "fence",
    "separator",
    "lspace",
    "rspace",
    "minsize",
    "maxsize",
    "linethickness",
    "displaystyle",
    "scriptlevel",
    "width",
    "height",
    "depth",
    "voffset",
    "accent",
    "accentunder",
    "notation",
    "columnspan",
    "class",
    "style",
    "dir",
];

/// Longer than any formula a person writes.
const MAX_TEX_BYTES: usize = 20_000;

/// `tex` as MathML, or its source between the dollars it was written with.
pub(super) fn formula(tex: &str, display: MathDisplay) -> String {
    mathml(tex, display).unwrap_or_else(|| {
        let fence = match display {
            MathDisplay::Inline => "$",
            MathDisplay::Block => "$$",
        };
        format!("<code>{fence}{}{fence}</code>", text(tex))
    })
}

fn mathml(tex: &str, display: MathDisplay) -> Option<String> {
    if tex.len() > MAX_TEX_BYTES || !is_readable(tex) {
        return None;
    }
    let config = MathCoreConfig {
        tags: TaggingStrategy::None,
        ..MathCoreConfig::default()
    };
    let converter = LatexToMathML::new(config, vec![]).ok()?;
    let written = converter.convert_with_local_state(tex, display).ok()?;
    checked(&written.mathml)
}

/// The markup again, tag by tag, or `None` when it holds anything else.
fn checked(mathml: &str) -> Option<String> {
    let mut out = String::with_capacity(mathml.len());
    let mut open: Vec<&str> = Vec::new();
    let mut rest = mathml;
    while let Some(start) = rest.find('<') {
        push_words(&mut out, &rest[..start]);
        let end = start + rest[start..].find('>')?;
        let tag = &rest[start + 1..end];
        rest = &rest[end + 1..];
        if let Some(name) = tag.strip_prefix('/') {
            (open.pop() == Some(name)).then_some(())?;
            out.push_str(&format!("</{name}>"));
            continue;
        }
        let is_empty = tag.ends_with('/');
        let tag = tag.trim_end_matches('/').trim_end();
        let name = tag.split(' ').next()?;
        TAGS.contains(&name).then_some(())?;
        out.push('<');
        out.push_str(name);
        let mut attributes = tag[name.len()..].trim_start();
        while !attributes.is_empty() {
            let (attribute, after) = attributes.split_once("=\"")?;
            let (value, after) = after.split_once('"')?;
            attributes = after.trim_start();
            ATTRIBUTES.contains(&attribute).then_some(())?;
            // The page's own colours are the ones that can be read.
            let is_a_colour = attribute == "style" && value.contains("color");
            let is_plain = !value.contains(['(', '\\', '&', '@', '<']);
            if !is_a_colour {
                is_plain.then_some(())?;
                out.push_str(&format!(" {attribute}=\"{value}\""));
            }
        }
        out.push('>');
        if is_empty {
            out.push_str(&format!("</{name}>"));
        } else {
            open.push(name);
        }
    }
    push_words(&mut out, rest);
    open.is_empty().then_some(out)
}

/// Text between tags, its `&…;` already written by the converter.
fn push_words(out: &mut String, words: &str) {
    out.push_str(&words.replace('>', "&gt;"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_are_typeset_or_show_their_source() {
        let html = formula("\\frac{a}{b} < \\text{x \\& y}", MathDisplay::Block);
        assert!(html.starts_with("<math display=\"block\">"), "{html}");
        assert!(html.contains("<mfrac>") && html.contains("&lt;"), "{html}");
        assert_eq!(
            formula("\\frac{a}{<b>", MathDisplay::Inline),
            "<code>$\\frac{a}{&lt;b&gt;$</code>"
        );
    }

    #[test]
    fn a_formula_nested_thousands_deep_shows_its_source() {
        let html = formula(&"\\sqrt{".repeat(3_000), MathDisplay::Block);
        assert!(html.starts_with("<code>"));
    }

    #[test]
    fn nothing_that_leads_somewhere_or_names_itself_passes() {
        for tex in [
            "\\href{javascript:alert(1)}{x}",
            "\\url{https://e.org}",
            "\\unknowncommand",
        ] {
            assert!(
                formula(tex, MathDisplay::Block).starts_with("<code>"),
                "{tex}"
            );
        }
        for markup in [
            "<math><script>x</script></math>",
            "<math><mi onclick=\"x\">x</mi></math>",
            "<math><mi style=\"background:url(x)\">x</mi></math>",
            "<math><mi>x</math>",
            "<math>",
        ] {
            assert_eq!(checked(markup), None, "{markup}");
        }
        assert!(!formula("\\color{red}x", MathDisplay::Inline).contains("color"));
    }
}
