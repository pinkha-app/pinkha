//! The name of a PDF file.

use super::named_file;

const EXTENSION: &str = "pdf";

/// The name to show: no folder, no extension, no mark of ours.
pub fn title(file: &str) -> &str {
    named_file::title(file, &[EXTENSION])
}

/// A name no other file has, from the one the PDF came with.
pub fn fresh_name(original: &str) -> String {
    named_file::fresh(title(original), EXTENSION, "Document")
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
