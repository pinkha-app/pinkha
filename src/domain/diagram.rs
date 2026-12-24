//! Diagrams: a code block whose language is Mermaid. The file keeps a plain
//! code block, which any editor reads.

pub fn is_diagram(language: &str) -> bool {
    // Obsidian takes the first word after the fence.
    language
        .split_whitespace()
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("mermaid"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mermaid_is_a_diagram() {
        assert!(is_diagram("mermaid"));
        assert!(is_diagram("Mermaid theme=dark"));
        assert!(!is_diagram("mermaidjs"));
        assert!(!is_diagram(""));
    }
}
