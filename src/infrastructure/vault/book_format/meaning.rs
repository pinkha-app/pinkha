//! Write a `.base` only when its meaning changes (VAULT-FORMAT § 17).
//!
//! Obsidian rewrites a `.base` when it opens it. Comparing texts would make
//! Pinkha and Obsidian take turns rewriting the same file, each turn carried
//! by iCloud to every device. So the comparison is on meaning: both texts
//! are parsed, put through Obsidian's own normalisation, and compared with
//! key order, quoting and number spelling ignored.

use super::base::{BaseContext, BaseExtras, write_base};
use super::error::VaultFormatError;
use super::obsidian::normalise;
use super::yaml::{self, Node};
use crate::domain::book::Book;

/// True when the two `.base` texts mean the same thing to Obsidian and to
/// Pinkha. Invalid YAML on either side is never equal.
pub fn base_meaning_eq(a: &str, b: &str) -> bool {
    match (yaml::load(a), yaml::load(b)) {
        (Ok(a), Ok(b)) => same_meaning(&normalise(&a), &normalise(&b)),
        _ => false,
    }
}

/// The text to write for `book`, or `None` when the file on disk already
/// says the same thing. `existing` is the file's current text, `None` when
/// there is no file yet.
///
/// Errors: the existing file is not valid YAML, or is not a Pinkha base —
/// Pinkha never overwrites either.
pub fn should_write(
    existing: Option<&str>,
    book: &Book,
    ctx: &BaseContext,
) -> Result<Option<String>, VaultFormatError> {
    let Some(existing) = existing else {
        return Ok(Some(write_base(book, ctx, None)));
    };
    let extras = BaseExtras::from_text(existing)?;
    let text = write_base(book, ctx, Some(&extras));
    Ok((!base_meaning_eq(existing, &text)).then_some(text))
}

fn same_meaning(a: &Node, b: &Node) -> bool {
    match (a, b) {
        (Node::Map(x), Node::Map(y)) => {
            x.len() == y.len()
                && x.iter().all(|(key, value)| {
                    y.iter()
                        .find(|(k, _)| k == key)
                        .is_some_and(|(_, other)| same_meaning(value, other))
                })
        }
        (Node::Seq(x), Node::Seq(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same_meaning(p, q))
        }
        (Node::Int(x), Node::Float(y)) | (Node::Float(y), Node::Int(x)) => (*x as f64) == *y,
        (Node::Float(x), Node::Float(y)) => x == y || (x.is_nan() && y.is_nan()),
        (x, y) => x == y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_quotes_and_prefixes_do_not_matter() {
        let pinkha = "filters:\n  and:\n    - '!x'\nviews:\n  - type: kanban\n    name: A\n    groupBy:\n      property: note.Statut\n      direction: ASC\npinkha:\n  icon: \"📚\"\n  n: 1.0\n";
        let obsidian = "pinkha:\n  n: 1\n  icon: 📚\nfilters:\n  and:\n    - \"!x\"\nviews:\n  - type: kanban\n    name: A\n    groupBy:\n      property: Statut\n      direction: ASC\n";
        assert!(base_meaning_eq(pinkha, obsidian));
    }

    #[test]
    fn values_and_list_order_matter() {
        assert!(!base_meaning_eq("a: [1, 2]\n", "a: [2, 1]\n"));
        assert!(!base_meaning_eq("a: \"1\"\n", "a: 1\n"));
        assert!(!base_meaning_eq("a: 1\n", "a: 1\nb: 2\n"));
        assert!(!base_meaning_eq("a: 1\n", "b: 1\n"));
        assert!(!base_meaning_eq("a: [1]\n", "a: [1, 2]\n"));
        assert!(!base_meaning_eq("a: 1.5\n", "a: 2.5\n"));
        assert!(base_meaning_eq("a: .nan\n", "a: .NaN\n"));
        assert!(!base_meaning_eq("a: [\n", "a: 1\n"));
    }

    #[test]
    fn should_write_refuses_what_is_not_pinkhas() {
        let book = Book::new(vec![], vec![]);
        let ctx = BaseContext::new("B");
        assert_eq!(
            should_write(Some("views: []\n"), &book, &ctx),
            Err(VaultFormatError::NotPinkhaBase)
        );
        assert!(matches!(
            should_write(Some("a: ["), &book, &ctx),
            Err(VaultFormatError::InvalidYaml(_))
        ));
        let first = should_write(None, &book, &ctx);
        assert!(matches!(first, Ok(Some(_))));
        if let Ok(Some(text)) = first {
            assert_eq!(should_write(Some(&text), &book, &ctx), Ok(None));
        }
    }
}
