//! Forgiving text matching for search.
//!
//! A query and a text are compared after both are *folded* the same way, so
//! that what a reader types finds what the writer wrote:
//!
//! | typed     | finds            | rule                                   |
//! |-----------|------------------|----------------------------------------|
//! | `ete`     | `été`            | accents dropped (NFKD + combining marks)|
//! | `davoir`  | `d'avoir`, `d’avoir` | apostrophes ignored                |
//! | `hesed`   | `ḥesed`          | ḥ decomposes to h + mark               |
//! | `olam`    | `ʿolam`          | ʾ ʿ (Hebrew transliteration) ignored   |
//! | `coeur`   | `cœur`           | œ → oe, æ → ae, ß → ss                 |
//! | `peut etre` | `peut-être`    | a dash counts as a space               |
//!
//! Folding changes lengths, so a folded text remembers, for each of its
//! characters, which character of the original it came from: a match found
//! in the folded text maps back to the original, to cut a snippet that keeps
//! the writer's spelling.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// A text folded for matching, with the way back to the original.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folded {
    text: String,
    /// `origin[i]` = index, in the original's chars, of folded char `i`.
    origin: Vec<usize>,
}

/// Characters that only mark an elision or a glottal stop: dropped.
fn is_apostrophe(c: char) -> bool {
    matches!(
        c,
        '\'' | '’' | '‘' | 'ʼ' | 'ʾ' | 'ʿ' | '`' | '´' | 'ʻ' | '\u{2032}'
    )
}

fn is_dash(c: char) -> bool {
    matches!(c, '-' | '‐' | '‑' | '‒' | '–' | '—' | '_')
}

impl Folded {
    pub fn new(original: &str) -> Self {
        let mut text = String::with_capacity(original.len());
        let mut origin = Vec::with_capacity(original.len());
        let push = |c: char, at: usize, text: &mut String, origin: &mut Vec<usize>| {
            text.push(c);
            origin.push(at);
        };
        for (at, c) in original.chars().enumerate() {
            if is_apostrophe(c) {
                continue;
            }
            if c.is_whitespace() || is_dash(c) {
                // One space for any run of spaces and dashes.
                if !text.ends_with(' ') {
                    push(' ', at, &mut text, &mut origin);
                }
                continue;
            }
            let ligature = match c {
                'œ' | 'Œ' => Some("oe"),
                'æ' | 'Æ' => Some("ae"),
                'ß' => Some("ss"),
                _ => None,
            };
            if let Some(expanded) = ligature {
                for e in expanded.chars() {
                    push(e, at, &mut text, &mut origin);
                }
                continue;
            }
            for d in std::iter::once(c).nfkd() {
                if is_combining_mark(d) {
                    continue;
                }
                for lower in d.to_lowercase() {
                    push(lower, at, &mut text, &mut origin);
                }
            }
        }
        Folded { text, origin }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The original char range `[start, end)` of the first match of an
    /// already folded `needle`, if any. An empty needle matches at the
    /// start, like `str::find("")` — the search's "empty query lists
    /// everything" contract rests on it.
    pub fn find(&self, needle: &str) -> Option<(usize, usize)> {
        if needle.is_empty() {
            return Some((0, 0));
        }
        let byte = self.text.find(needle)?;
        let first = self.text[..byte].chars().count();
        let last = first + needle.chars().count() - 1;
        Some((self.origin[first], self.origin[last] + 1))
    }

    pub fn contains(&self, needle: &str) -> bool {
        self.text.contains(needle)
    }
}

/// A query folded like the texts it is compared to, without the spaces a
/// keyboard leaves at either end.
pub fn fold_query(query: &str) -> String {
    Folded::new(query).as_str().trim().to_string()
}

/// Text as a reader orders it: case and accents ignored (`Été` with the
/// E's, not after `Zèbre`), the exact spelling only breaking ties so the
/// order stays stable. Shared by a book's Name column (#408) and the
/// Books tab's Name sort.
pub fn reading_order(x: &str, y: &str) -> std::cmp::Ordering {
    Folded::new(x)
        .as_str()
        .cmp(Folded::new(y).as_str())
        .then_with(|| x.cmp(y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finds(text: &str, typed: &str) -> bool {
        Folded::new(text).contains(&fold_query(typed))
    }

    #[test]
    fn accents_are_ignored_both_ways() {
        assert!(finds("Un été à Lisbonne", "ete"));
        assert!(finds("Un ete à Lisbonne", "été"));
        assert!(finds("ÉCOLE", "ecole"));
        assert!(finds("ça", "ca"));
    }

    #[test]
    fn apostrophes_are_ignored() {
        assert!(finds("au lieu d'avoir", "davoir"));
        assert!(finds("au lieu d’avoir", "d'avoir"));
        assert!(finds("au lieu davoir", "d’avoir"));
        assert!(finds("l'Éternel", "leternel"));
    }

    #[test]
    fn hebrew_transliteration_folds_to_plain_letters() {
        assert!(finds("le ḥesed de Dieu", "hesed"));
        assert!(finds("ʿolam", "olam"));
        assert!(finds("beʾreshit", "bereshit"));
    }

    #[test]
    fn ligatures_and_dashes() {
        assert!(finds("de tout cœur", "coeur"));
        assert!(finds("peut-être", "peut etre"));
        assert!(finds("peut  –  être", "peut etre"));
    }

    #[test]
    fn a_match_maps_back_to_the_original_spelling() {
        let text = "Il dit : « d’avoir été là »";
        let folded = Folded::new(text);
        let (start, end) = folded.find(&fold_query("davoir ete")).expect("match");
        let original: String = text.chars().skip(start).take(end - start).collect();
        assert_eq!(original, "d’avoir été");
    }

    #[test]
    fn an_empty_query_matches_everything_as_before() {
        // `search_leaves("")` lists every leaf (tests/e2e_search.rs).
        assert!(finds("anything", ""));
        assert!(finds("anything", "   "));
    }
}
