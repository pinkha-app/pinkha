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
//! | `be`      | `bə`             | ə → e (Hebrew transliteration)         |
//!
//! Verses of the ONT Bible get two more rules, agreed with the ONT apps so
//! that a word is found the same way everywhere (#558): a hyphen between two
//! letters is dropped, and `th` counts as `t`. `Bə-řéʾshīth` folds to
//! `bereshit`. They stay out of ordinary notes, where `thé` is not `té`.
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
    /// `end[i]` = index just past the last original char folded into `i`;
    /// further than `origin[i] + 1` when several chars became one.
    end: Vec<usize>,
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

/// Which rules a text is folded with.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rules {
    Note,
    Transliteration,
}

/// Whether the dash at `at` sits inside a word (`Bə-řéʾshīth`), and not
/// between numbers (`1-3`) or words set apart by spaces.
fn joins_two_letters(chars: &[char], at: usize) -> bool {
    let letter = |c: Option<&char>| c.is_some_and(|c| c.is_alphabetic() || is_combining_mark(*c));
    letter(at.checked_sub(1).and_then(|i| chars.get(i))) && letter(chars.get(at + 1))
}

impl Folded {
    /// Folded for ordinary notes, titles and names.
    pub fn new(original: &str) -> Self {
        Self::with_rules(original, Rules::Note)
    }

    /// Folded for the verses of the ONT Bible.
    pub fn transliteration(original: &str) -> Self {
        Self::with_rules(original, Rules::Transliteration)
    }

    fn with_rules(original: &str, rules: Rules) -> Self {
        let chars: Vec<char> = original.chars().collect();
        let mut folded = Folded {
            text: String::with_capacity(original.len()),
            origin: Vec::with_capacity(chars.len()),
            end: Vec::with_capacity(chars.len()),
        };
        let transliterated = rules == Rules::Transliteration;
        for (at, &c) in chars.iter().enumerate() {
            if is_apostrophe(c) {
                continue;
            }
            if c.is_whitespace() || is_dash(c) {
                if transliterated && is_dash(c) && joins_two_letters(&chars, at) {
                    continue;
                }
                // One space for any run of spaces and dashes.
                if !folded.text.ends_with(' ') {
                    folded.push(' ', at);
                }
                continue;
            }
            let ligature = match c {
                'œ' | 'Œ' => Some("oe"),
                'æ' | 'Æ' => Some("ae"),
                'ß' => Some("ss"),
                'ə' | 'Ə' | 'ǝ' | 'Ǝ' => Some("e"),
                _ => None,
            };
            if let Some(expanded) = ligature {
                for e in expanded.chars() {
                    folded.push(e, at);
                }
                continue;
            }
            for d in std::iter::once(c).nfkd() {
                if is_combining_mark(d) {
                    continue;
                }
                for lower in d.to_lowercase() {
                    if transliterated && lower == 'h' && folded.text.ends_with('t') {
                        // `th` is one sound: the `t` now covers both chars.
                        if let Some(end) = folded.end.last_mut() {
                            *end = at + 1;
                        }
                        continue;
                    }
                    folded.push(lower, at);
                }
            }
        }
        folded
    }

    fn push(&mut self, c: char, at: usize) {
        self.text.push(c);
        self.origin.push(at);
        self.end.push(at + 1);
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
        Some((self.origin[first], self.end[last]))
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

/// A search query, folded once under each set of rules.
pub struct Query {
    note: String,
    transliteration: String,
}

impl Query {
    pub fn new(query: &str) -> Self {
        Query {
            note: fold_query(query),
            transliteration: Folded::transliteration(query).as_str().trim().to_string(),
        }
    }

    /// What a folded note, or a folded verse, must hold to match.
    pub fn folded(&self) -> [&str; 2] {
        [&self.note, &self.transliteration]
    }

    /// The first match in a note's text, as an original char range.
    pub fn find_in_note(&self, text: &str) -> Option<(usize, usize)> {
        Folded::new(text).find(&self.note)
    }

    /// The first match in verse text, as an original char range.
    pub fn find_in_verse(&self, text: &str) -> Option<(usize, usize)> {
        Folded::transliteration(text).find(&self.transliteration)
    }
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

    fn finds_verse(text: &str, typed: &str) -> bool {
        Query::new(typed).find_in_verse(text).is_some()
    }

    #[test]
    fn verses_fold_like_the_ont_apps() {
        // The vectors agreed with the ONT pipeline and reader (#558).
        assert_eq!(Folded::transliteration("Bə-řéʾshīth").as_str(), "bereshit");
        assert_eq!(Folded::transliteration("řūaḥ").as_str(), "ruah");
        for typed in ["bereshit", "Bereshith", "be-reshit", "Bə-řéʾshīth"] {
            assert!(finds_verse("Bə-řéʾshīth 1:1-3", typed), "{typed}");
        }
        assert!(finds_verse("Bə-řéʾshīth 1:1-3", "1-3"));
        assert_eq!(Folded::transliteration("1-3").as_str(), "1 3");
    }

    #[test]
    fn notes_keep_th_and_their_dashes() {
        assert!(!finds("du thé", "té"));
        assert!(finds("peut-être", "peut etre"));
        assert!(finds("bərit", "berit"), "ə reads e everywhere");
    }

    #[test]
    fn a_verse_match_maps_back_to_the_whole_original_word() {
        let text = "dans Bə-řéʾshīth, au début";
        let (start, end) = Query::new("bereshit").find_in_verse(text).expect("match");
        let original: String = text.chars().skip(start).take(end - start).collect();
        assert_eq!(original, "Bə-řéʾshīth");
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
