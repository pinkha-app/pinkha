//! A shelf's `.pinkha.yaml` (`VAULT-FORMAT.md` § 2.1).
//!
//! ```yaml
//! kind: shelf
//! id: 9cf40adb-cfe5-4883-b832-0b02d97529e6
//! name: "Recettes: hiver"   # only when the folder name cannot carry it (§ 3)
//! icon: 🍞
//! order: 2
//! created: 2026-03-04T09:12:00Z
//! deleted: 2026-12-16T10:00:00+01:00   # in the compost only (§ 20)
//! ```
//!
//! Keys Pinkha does not know are kept, in their place.

use uuid::Uuid;

use crate::infrastructure::vault::VaultFormatError;
use crate::infrastructure::vault::yaml::{self, Node, map_remove, map_set};

#[derive(Debug, Clone, PartialEq)]
pub struct ShelfFile {
    entries: Vec<(String, Node)>,
}

impl Default for ShelfFile {
    fn default() -> Self {
        Self {
            entries: vec![("kind".into(), Node::str("shelf"))],
        }
    }
}

impl ShelfFile {
    pub fn parse(text: &str) -> Result<Self, VaultFormatError> {
        match yaml::load(text)? {
            Node::Map(entries) => Ok(Self { entries }),
            _ => Err(VaultFormatError::invalid(".pinkha.yaml", "not a mapping")),
        }
    }

    pub fn text(&self) -> String {
        yaml::emit(&Node::Map(self.entries.clone()))
    }

    fn get(&self, key: &str) -> Option<String> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| v.scalar_text())
            .filter(|v| !v.is_empty())
    }

    fn put(&mut self, key: &str, value: Option<Node>) {
        match value {
            Some(node) => map_set(&mut self.entries, key, node),
            None => map_remove(&mut self.entries, key),
        }
    }

    pub fn id(&self) -> Option<Uuid> {
        self.get("id").and_then(|s| Uuid::parse_str(s.trim()).ok())
    }

    pub fn set_id(&mut self, id: Uuid) {
        self.put("id", Some(Node::str(id.to_string())));
    }

    /// An empty name is a name — a shelf can be left blank, and its folder
    /// is then `Sans titre` — not the absence of one, which means « the
    /// folder's ».
    pub fn name(&self) -> Option<String> {
        self.entries
            .iter()
            .find(|(k, _)| k == "name")
            .and_then(|(_, v)| v.scalar_text())
    }

    pub fn set_name(&mut self, name: Option<&str>) {
        self.put("name", name.map(Node::str));
    }

    pub fn icon(&self) -> Option<String> {
        self.get("icon")
    }

    pub fn set_icon(&mut self, icon: Option<&str>) {
        self.put("icon", icon.filter(|i| !i.is_empty()).map(Node::str));
    }

    pub fn order(&self) -> Option<i32> {
        self.entries
            .iter()
            .find(|(k, _)| k == "order")
            .and_then(|(_, v)| match v {
                Node::Int(i) => i32::try_from(*i).ok(),
                Node::Str(s) => s.trim().parse().ok(),
                _ => None,
            })
    }

    pub fn set_order(&mut self, order: Option<i32>) {
        self.put("order", order.map(|o| Node::Int(i64::from(o))));
    }

    pub fn created(&self) -> Option<String> {
        self.get("created")
    }

    pub fn set_created(&mut self, created: &str) {
        self.put("created", Some(Node::str(created)));
    }

    pub fn deleted(&self) -> Option<String> {
        self.get("deleted")
    }

    pub fn set_deleted(&mut self, deleted: Option<&str>) {
        self.put("deleted", deleted.map(Node::str));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sample_shelf_reads() {
        let text = "kind: shelf\nid: 9cf40adb-cfe5-4883-b832-0b02d97529e6\nicon: \"🍞\"\norder: 2\ncreated: 2026-03-04T09:12:00Z\n";
        let file = ShelfFile::parse(text).unwrap();
        assert_eq!(
            file.id(),
            Uuid::parse_str("9cf40adb-cfe5-4883-b832-0b02d97529e6").ok()
        );
        assert_eq!(file.icon().as_deref(), Some("🍞"));
        assert_eq!(file.order(), Some(2));
        assert_eq!(file.created().as_deref(), Some("2026-03-04T09:12:00Z"));
        assert_eq!(file.name(), None);
        assert_eq!(file.deleted(), None);
    }

    #[test]
    fn writes_keep_unknown_keys_in_place() {
        let mut file = ShelfFile::parse("kind: shelf\ncolor: teal\norder: 1\n").unwrap();
        file.set_order(Some(4));
        file.set_icon(Some("📚"));
        file.set_name(Some("A: B"));
        file.set_deleted(Some("2026-12-16T10:00:00+01:00"));
        let again = ShelfFile::parse(&file.text()).unwrap();
        assert_eq!(again.order(), Some(4));
        assert_eq!(again.icon().as_deref(), Some("📚"));
        assert_eq!(again.name().as_deref(), Some("A: B"));
        assert!(
            file.text()
                .starts_with("kind: shelf\ncolor: teal\norder: 4\n")
        );
        file.set_icon(None);
        file.set_deleted(None);
        file.set_order(None);
        assert_eq!(file.icon(), None);
        assert_eq!(file.deleted(), None);
        assert_eq!(file.order(), None);
        assert!(ShelfFile::parse("- a\n").is_err());
        assert!(ShelfFile::parse("order: \"7\"\n").unwrap().order() == Some(7));
    }

    #[test]
    fn a_new_file_says_it_is_a_shelf() {
        let mut file = ShelfFile::default();
        let id = Uuid::new_v4();
        file.set_id(id);
        file.set_created("2026-12-16T10:00:00+01:00");
        assert_eq!(ShelfFile::parse(&file.text()).unwrap().id(), Some(id));
        assert!(file.text().starts_with("kind: shelf\n"));
    }
}
