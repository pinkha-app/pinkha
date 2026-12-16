//! Identifiers the format derives instead of storing (`VAULT-FORMAT.md`
//! §§ 5.2 and 8.2). All are UUID v5: the same input always gives the same
//! id, so a re-index finds the same leaves and blocks without a database.

use std::collections::HashSet;

use uuid::Uuid;

/// The namespace of Pinkha's provisional leaf ids: the v5 UUID of the URL
/// `https://pinkha.app/vault` in the standard URL namespace (RFC 9562).
pub fn pinkha_namespace() -> Uuid {
    Uuid::new_v5(&Uuid::NAMESPACE_URL, b"https://pinkha.app/vault")
}

/// The id of a file that has none yet (§ 5.2), from its path in the vault.
/// It is written into the file at Pinkha's first write there, never on read.
pub fn provisional_leaf_id(relative_path: &str) -> Uuid {
    Uuid::new_v5(&pinkha_namespace(), relative_path.as_bytes())
}

/// The id of a block that carries `^reference` (§ 8.2).
pub fn block_id_for_reference(leaf_id: Uuid, reference: &str) -> Uuid {
    Uuid::new_v5(&leaf_id, format!("^{reference}").as_bytes())
}

/// The id of a block without `^id`, from its position (`2.0.1`): stable as
/// long as the structure does not move — what N1 lets change.
pub fn block_id_for_path(leaf_id: Uuid, path: &[usize]) -> Uuid {
    let path = path
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(".");
    Uuid::new_v5(&leaf_id, path.as_bytes())
}

/// A `^id` as Obsidian accepts it: letters, digits and dashes.
pub fn is_block_reference(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// A new `^id`: six characters `[a-z0-9]`, unique among `taken` (§ 8.2).
pub fn new_block_reference(taken: &HashSet<String>) -> String {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    loop {
        let bytes = Uuid::new_v4().into_bytes();
        let candidate: String = bytes[..6]
            .iter()
            .map(|b| char::from(ALPHABET[usize::from(*b) % ALPHABET.len()]))
            .collect();
        if !taken.contains(&candidate) {
            return candidate;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derived_ids_are_stable_and_distinct() {
        let leaf = provisional_leaf_id("Note écrite par Obsidian.md");
        assert_eq!(leaf, provisional_leaf_id("Note écrite par Obsidian.md"));
        assert_ne!(leaf, provisional_leaf_id("Autre.md"));
        assert_eq!(leaf.get_version_num(), 5);
        assert_eq!(
            block_id_for_reference(leaf, "p4k9x2"),
            block_id_for_reference(leaf, "p4k9x2")
        );
        assert_ne!(
            block_id_for_path(leaf, &[2, 0]),
            block_id_for_path(leaf, &[2, 1])
        );
        assert_ne!(
            block_id_for_path(leaf, &[1]),
            block_id_for_reference(leaf, "1")
        );
    }

    #[test]
    fn new_references_have_obsidians_shape_and_are_unique() {
        let mut taken = HashSet::new();
        for _ in 0..200 {
            let reference = new_block_reference(&taken);
            assert_eq!(reference.len(), 6);
            assert!(is_block_reference(&reference));
            assert!(taken.insert(reference));
        }
        assert!(!is_block_reference(""));
        assert!(!is_block_reference("a b"));
    }
}
