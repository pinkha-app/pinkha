//! The name of a PDF file. A picture is named by a UUID alone; a PDF is known
//! by its name, so its file keeps it: `Report 2024-1f3a9c02.pdf`.

use uuid::Uuid;

const EXTENSION: &str = ".pdf";
const MARK_LENGTH: usize = 8;
const LONGEST_NAME: usize = 80;

/// The name to show: no folder, no extension, no mark of ours.
pub fn title(file: &str) -> &str {
    let name = file.rsplit('/').next().unwrap_or(file);
    let stem = match name.len().checked_sub(EXTENSION.len()) {
        Some(at) if name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(EXTENSION) => {
            &name[..at]
        }
        _ => name,
    };
    match stem.rsplit_once('-') {
        Some((words, mark))
            if !words.is_empty()
                && mark.len() == MARK_LENGTH
                && mark.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) =>
        {
            words
        }
        _ => stem,
    }
}

/// A name no other file has, from the one the PDF came with, and that both a
/// file system and a wikilink can hold.
pub fn fresh_name(original: &str) -> String {
    let words: String = title(original)
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '#' | '^' | '[' | ']' | '|' | '%' | '*' | '?' | '"' | '<' | '>' => {
                ' '
            }
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let mut name = String::new();
    for word in words.split_whitespace() {
        let word: String = word.chars().take(LONGEST_NAME).collect();
        if name.chars().count() + word.chars().count() >= LONGEST_NAME && !name.is_empty() {
            break;
        }
        if !name.is_empty() {
            name.push(' ');
        }
        name.push_str(&word);
    }
    let name = name.trim_start_matches('.').trim_start();
    let name = if name.is_empty() { "Document" } else { name };
    let mark = Uuid::new_v4().simple().to_string();
    format!("{name}-{}{EXTENSION}", &mark[..MARK_LENGTH])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pdf_keeps_the_name_it_came_with() {
        for (original, shown) in [
            ("Rapport d'été 2024.pdf", "Rapport d'été 2024"),
            ("Folder/scan.PDF", "scan"),
            ("a#b [1]|c.pdf", "a b 1 c"),
            ("../../.hidden.pdf", "hidden"),
            (".pdf", "Document"),
            ("", "Document"),
        ] {
            let fresh = fresh_name(original);
            assert_eq!(title(&fresh), shown, "{original}");
            assert!(!fresh.contains('/') && !fresh.starts_with('.'), "{fresh}");
            assert_ne!(fresh, fresh_name(original));
            assert_eq!(title(&fresh_name(&fresh)), shown);
        }
    }

    #[test]
    fn a_long_name_stays_a_file_name() {
        for long in ["é".repeat(300), "mot ".repeat(100)] {
            assert!(fresh_name(&format!("{long}.pdf")).len() < 255);
        }
    }

    #[test]
    fn a_name_from_elsewhere_is_shown_whole() {
        assert_eq!(title("Invoice-2024.pdf"), "Invoice-2024");
        assert_eq!(title("é"), "é");
        assert_eq!(title("x-deadbeefs.pdf"), "x-deadbeefs");
    }
}
