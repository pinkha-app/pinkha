//! Titles to file names (`VAULT-FORMAT.md` § 3).
//!
//! A leaf's file name is **derived** from its plain title; the exact title
//! lives in the `title` key only when the name cannot carry it (O7-C). The
//! leaf codec uses this derivation to tell whether a `title` key still agrees
//! with the file name, and the vault store will use it to name files.

use unicode_normalization::UnicodeNormalization;

/// The name given to a leaf whose title leaves nothing usable.
pub const UNTITLED: &str = "Sans titre";

/// APFS allows 255 bytes per name; this leaves room for ` 99` and `.md`.
const MAX_STEM_BYTES: usize = 200;

const WINDOWS_RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// The file name (without `.md`) for a plain title, in NFC.
pub fn file_stem_for_title(title: &str) -> String {
    let mut stem = String::with_capacity(title.len());
    let mut last_was_replacement_dash = false;
    for c in title.nfc() {
        let replacement = match c {
            '/' | '\\' | ':' | '*' | '?' | '<' | '>' | '|' | '#' | '^' => Some('-'),
            '"' => Some('\''),
            '[' => Some('('),
            ']' => Some(')'),
            c if (c as u32) < 0x20 || c == '\u{7F}' => {
                continue;
            }
            _ => None,
        };
        match replacement {
            Some('-') => {
                // Dashes created by replacements merge into one.
                if !(last_was_replacement_dash || stem.ends_with('-')) {
                    stem.push('-');
                }
                last_was_replacement_dash = true;
            }
            Some(other) => {
                stem.push(other);
                last_was_replacement_dash = false;
            }
            None => {
                if c == '-' && last_was_replacement_dash {
                    continue;
                }
                stem.push(c);
                last_was_replacement_dash = false;
            }
        }
    }
    let mut stem = trim_name(stem.trim());
    if stem.len() > MAX_STEM_BYTES {
        let mut cut = MAX_STEM_BYTES;
        while !stem.is_char_boundary(cut) {
            cut -= 1;
        }
        stem = trim_name(&stem[..cut]);
    }
    if stem.is_empty() {
        return UNTITLED.to_string();
    }
    if stem.starts_with('.') {
        stem.insert(0, '_');
    }
    if WINDOWS_RESERVED
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(&stem))
    {
        stem.push('_');
    }
    stem
}

/// Windows refuses a name ending in a dot or a blank.
fn trim_name(name: &str) -> String {
    name.trim_end_matches(|c: char| c == '.' || c.is_whitespace())
        .trim_start()
        .to_string()
}

/// The stem without a duplicate suffix (` 2`, ` 3`…, § 3.3), when it has one.
pub fn without_duplicate_suffix(stem: &str) -> Option<&str> {
    let (base, number) = stem.rsplit_once(' ')?;
    let is_suffix = !base.is_empty()
        && !number.is_empty()
        && !number.starts_with('0')
        && number.chars().all(|c| c.is_ascii_digit());
    is_suffix.then_some(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forbidden_characters_are_replaced() {
        assert_eq!(file_stem_for_title("Titre : option C"), "Titre - option C");
        assert_eq!(file_stem_for_title("a/b\\c"), "a-b-c");
        assert_eq!(file_stem_for_title("Le \"mot\""), "Le 'mot'");
        assert_eq!(file_stem_for_title("[note]"), "(note)");
        assert_eq!(file_stem_for_title("a#^b"), "a-b");
        assert_eq!(file_stem_for_title("a?-b"), "a-b");
        assert_eq!(file_stem_for_title("line\nbreak"), "linebreak");
        assert_eq!(file_stem_for_title("a--b"), "a--b");
    }

    #[test]
    fn forbidden_forms_are_fixed() {
        assert_eq!(file_stem_for_title(""), UNTITLED);
        assert_eq!(file_stem_for_title("///"), "-");
        assert_eq!(file_stem_for_title("  "), UNTITLED);
        assert_eq!(file_stem_for_title(".hidden"), "_.hidden");
        assert_eq!(file_stem_for_title("end. "), "end");
        assert_eq!(file_stem_for_title("con"), "con_");
        let long = "é".repeat(150);
        let stem = file_stem_for_title(&long);
        assert!(stem.len() <= MAX_STEM_BYTES);
        assert!(stem.chars().all(|c| c == 'é'));
    }

    #[test]
    fn names_are_written_in_nfc() {
        assert_eq!(file_stem_for_title("E\u{301}te\u{301}"), "Été");
    }

    #[test]
    fn duplicate_suffixes_are_recognised() {
        assert_eq!(without_duplicate_suffix("Note 2"), Some("Note"));
        assert_eq!(without_duplicate_suffix("Note 12"), Some("Note"));
        assert_eq!(without_duplicate_suffix("Note"), None);
        assert_eq!(without_duplicate_suffix("Note 02"), None);
        assert_eq!(without_duplicate_suffix(" 2"), None);
    }
}
