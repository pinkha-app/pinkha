//! The files a leaf's blocks name — pictures, PDFs, videos — as the
//! migration copies them into `_assets/` and the vault index remembers them
//! (#659). One definition for both, so what the conversion copied and what a
//! later catch-up looks for never disagree.

use std::collections::BTreeSet;

use crate::domain::leaf::{Block, BlockContent};

/// What the blocks of a leaf name, children included.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlockFiles {
    /// Bare names (`<uuid>.png`): files of `_assets/`, and of the device's
    /// own folder of pictures.
    pub names: BTreeSet<String>,
    /// Blocks naming a path of the vault (`Folder/photo.png`, from
    /// Obsidian): the vault holds that file where it is, nothing to copy.
    pub paths: u32,
}

pub fn block_files(blocks: &[Block]) -> BlockFiles {
    let mut found = BlockFiles::default();
    collect(blocks, &mut found);
    found
}

fn collect(blocks: &[Block], found: &mut BlockFiles) {
    for block in blocks {
        if let BlockContent::Image { file, .. }
        | BlockContent::Pdf { file, .. }
        | BlockContent::Video { file, .. } = &block.content
        {
            if file.contains('/') || file.is_empty() {
                found.paths += 1;
            } else {
                found.names.insert(file.clone());
            }
        }
        collect(&block.children, found);
    }
}

/// The name a file a leaf names has in the device's folder of pictures. A
/// bare name keeps itself. A path of the vault (`Folder/photo.png`, from
/// Obsidian) cannot: the folder is flat, and two folders of the vault may
/// each hold a `photo.png`. It becomes `vault-<hash of the path>-photo.png`
/// — the same on every device and at every launch, distinct for each path.
pub fn device_name(file: &str) -> String {
    if !file.contains('/') {
        return file.to_string();
    }
    let base = file.rsplit('/').next().unwrap_or_default();
    format!("vault-{:016x}-{base}", fnv1a(file.as_bytes()))
}

/// FNV-1a, 64 bits: stable across builds and platforms, unlike
/// `DefaultHasher`. A name, not a secret.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::leaf::ImageWidth;

    fn block(content: BlockContent, children: Vec<Block>) -> Block {
        let mut block = Block::new(content);
        block.children = children;
        block
    }

    fn picture(file: &str) -> BlockContent {
        BlockContent::Image {
            file: file.to_string(),
            caption: Vec::new(),
            width: ImageWidth::default(),
        }
    }

    #[test]
    fn nested_pictures_are_found_once_and_paths_are_only_counted() {
        let blocks = vec![
            block(picture("a.png"), vec![block(picture("b.jpg"), vec![])]),
            block(picture("a.png"), vec![]),
            block(picture("Folder/photo.png"), vec![]),
            block(picture(""), vec![]),
        ];
        let found = block_files(&blocks);
        assert_eq!(
            found.names.into_iter().collect::<Vec<_>>(),
            vec!["a.png".to_string(), "b.jpg".to_string()]
        );
        assert_eq!(found.paths, 2);
    }

    #[test]
    fn a_bare_name_keeps_itself_on_the_device() {
        assert_eq!(device_name("c0ffee.png"), "c0ffee.png");
    }

    #[test]
    fn two_folders_holding_the_same_name_get_two_device_names() {
        let a = device_name("Trips/photo.png");
        let b = device_name("Garden/photo.png");
        assert_ne!(a, b);
        assert!(a.starts_with("vault-") && a.ends_with("-photo.png"), "{a}");
        assert!(!a.contains('/'));
        assert_eq!(a, device_name("Trips/photo.png"), "stable");
    }
}
