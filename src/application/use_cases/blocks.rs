use crate::application::error::PinkhaError;
use crate::application::unit_of_work::UnitOfWork;
use crate::application::use_cases::leaf::find_block_mut;
use crate::domain::leaf::{Block, BlockContent, Leaf, MAX_LIST_START};
use uuid::Uuid;

/// Appends a new block to the leaf's top-level block list and persists.
pub fn add_block(
    uow: &dyn UnitOfWork,
    id: Uuid,
    content: BlockContent,
) -> Result<Leaf, PinkhaError> {
    let repo = uow.leaves();
    let mut doc = repo.load(id)?;
    doc.add_block(content);
    repo.save(&doc)?;
    Ok(doc)
}

/// Replaces the content of an existing block (e.g. toggle todo, type conversion) and persists.
pub fn update_block(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    block_id: Uuid,
    new_content: BlockContent,
) -> Result<(), PinkhaError> {
    let repo = uow.leaves();
    let mut doc = repo.load(leaf_id)?;
    let block = find_block_mut(&mut doc.blocks, block_id).ok_or(PinkhaError::NotFound(block_id))?;
    let before = std::mem::replace(&mut block.content, new_content);
    // Its text was edited, not its box.
    let is_same_task = match (&before, &block.content) {
        (BlockContent::Todo { done: a, .. }, BlockContent::Todo { done: b, .. }) => a == b,
        _ => false,
    };
    if !is_same_task {
        block.task_mark = None;
    }
    repo.save(&doc)
}

/// Sets (or clears with `None`) the block-level text color and persists.
///
/// The color is a color name (e.g. `"red"`, `"blue"`) and applies at render
/// time to every span that has no inline color of its own — inline colors
/// always win over the block color.
pub fn set_block_color(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    block_id: Uuid,
    color: Option<String>,
) -> Result<(), PinkhaError> {
    let repo = uow.leaves();
    let mut doc = repo.load(leaf_id)?;
    let block = find_block_mut(&mut doc.blocks, block_id).ok_or(PinkhaError::NotFound(block_id))?;
    block.color = color;
    repo.save(&doc)
}

/// Sets (or clears with `None`) the block-level *background* color and
/// persists. Independent from [`set_block_color`] — the editor paints a
/// soft tinted band behind the whole block (Craft / Notion highlight).
pub fn set_block_background_color(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    block_id: Uuid,
    background_color: Option<String>,
) -> Result<(), PinkhaError> {
    let repo = uow.leaves();
    let mut doc = repo.load(leaf_id)?;
    let block = find_block_mut(&mut doc.blocks, block_id).ok_or(PinkhaError::NotFound(block_id))?;
    block.background_color = background_color;
    repo.save(&doc)
}

/// Sets (or clears with `None`) the per-block writing direction.
/// Values: `"ltr"`, `"rtl"`, or `None` to inherit the leaf-level
/// setting. The rendering layer applies the corresponding
/// `NSTextAlignment` + `UISemanticContentAttribute` so the text
/// editor (and the row chrome around it) flips accordingly.
pub fn set_block_text_direction(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    block_id: Uuid,
    text_direction: Option<String>,
) -> Result<(), PinkhaError> {
    let repo = uow.leaves();
    let mut doc = repo.load(leaf_id)?;
    let block = find_block_mut(&mut doc.blocks, block_id).ok_or(PinkhaError::NotFound(block_id))?;
    block.text_direction = text_direction;
    repo.save(&doc)
}

/// Makes a numbered item start a list at `start`, or go on with the list
/// before it (`None`).
pub fn set_list_start(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    block_id: Uuid,
    start: Option<u32>,
) -> Result<(), PinkhaError> {
    if start.is_some_and(|n| n > MAX_LIST_START) {
        return Err(PinkhaError::InvalidOperation(format!(
            "a list starts at {MAX_LIST_START} at most"
        )));
    }
    let repo = uow.leaves();
    let mut leaf = repo.load(leaf_id)?;
    let block =
        find_block_mut(&mut leaf.blocks, block_id).ok_or(PinkhaError::NotFound(block_id))?;
    if !matches!(block.content, BlockContent::NumberedListItem(_)) {
        return Err(PinkhaError::InvalidOperation(
            "only a numbered item starts a list".to_string(),
        ));
    }
    block.list_start = start;
    repo.save(&leaf)
}

/// Sets what is in a task's box: ` `, `x`, or a mark such as `/` or `-`.
pub fn set_task_state(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    block_id: Uuid,
    state: char,
) -> Result<(), PinkhaError> {
    let repo = uow.leaves();
    let mut leaf = repo.load(leaf_id)?;
    let block =
        find_block_mut(&mut leaf.blocks, block_id).ok_or(PinkhaError::NotFound(block_id))?;
    if !block.set_task_state(state) {
        return Err(PinkhaError::InvalidOperation(
            "only a task has a state, of one character".to_string(),
        ));
    }
    repo.save(&leaf)
}

/// Duplicates a block (with all its descendants) and inserts the copy
/// directly after the original, at the same level in the tree. Every
/// block (and child block) in the clone receives a fresh UUID so the
/// editor can address them independently.
///
/// Returns the new top-level block id so callers can focus / scroll
/// to the freshly inserted copy. `NotFound` if `block_id` is unknown.
pub fn duplicate_block(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    block_id: Uuid,
) -> Result<Uuid, PinkhaError> {
    let repo = uow.leaves();
    let mut doc = repo.load(leaf_id)?;
    let new_id =
        duplicate_in_tree(&mut doc.blocks, block_id).ok_or(PinkhaError::NotFound(block_id))?;
    repo.save(&doc)?;
    Ok(new_id)
}

/// Walks the tree looking for `block_id`. On match, clones the block
/// (regenerating every UUID recursively), inserts the clone right
/// after the original, and returns the clone's id. Returns `None`
/// if the block isn't in this subtree.
fn duplicate_in_tree(blocks: &mut Vec<Block>, block_id: Uuid) -> Option<Uuid> {
    if let Some(pos) = blocks.iter().position(|b| b.id == block_id) {
        let mut clone = clone_with_fresh_ids(&blocks[pos]);
        // The copy comes after the item: it goes on with its list.
        clone.list_start = None;
        let new_id = clone.id;
        blocks.insert(pos + 1, clone);
        return Some(new_id);
    }
    for block in blocks.iter_mut() {
        if let Some(id) = duplicate_in_tree(&mut block.children, block_id) {
            return Some(id);
        }
    }
    None
}

/// Deep-clones a block, assigning a fresh `Uuid` to it and every
/// descendant. Preserves content and color verbatim.
fn clone_with_fresh_ids(block: &Block) -> Block {
    Block {
        id: Uuid::new_v4(),
        content: block.content.clone(),
        color: block.color.clone(),
        background_color: block.background_color.clone(),
        text_direction: block.text_direction.clone(),
        list_start: block.list_start,
        task_mark: block.task_mark,
        children: block.children.iter().map(clone_with_fresh_ids).collect(),
    }
}

/// Deletes a block (and all its descendants) from the leaf tree and persists.
pub fn delete_block(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    block_id: Uuid,
) -> Result<(), PinkhaError> {
    let repo = uow.leaves();
    let mut doc = repo.load(leaf_id)?;
    if !delete_from_tree(&mut doc.blocks, block_id) {
        return Err(PinkhaError::NotFound(block_id));
    }
    repo.save(&doc)
}

/// Reorders the top-level blocks according to the supplied list of UUIDs.
///
/// Blocks not present in `order` are preserved and appended at the end.
pub fn reorder_blocks(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    order: Vec<Uuid>,
) -> Result<(), PinkhaError> {
    let repo = uow.leaves();
    let mut doc = repo.load(leaf_id)?;
    let mut reordered: Vec<Block> = Vec::with_capacity(doc.blocks.len());
    for id in &order {
        if let Some(pos) = doc.blocks.iter().position(|b| b.id == *id) {
            reordered.push(doc.blocks.remove(pos));
        }
    }
    reordered.extend(doc.blocks);
    doc.blocks = reordered;
    repo.save(&doc)
}

/// Reorders the children of a parent block according to the supplied list of UUIDs.
///
/// Children not present in `order` are preserved and appended at the end.
pub fn reorder_child_blocks(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    parent_id: Uuid,
    order: Vec<Uuid>,
) -> Result<(), PinkhaError> {
    let repo = uow.leaves();
    let mut doc = repo.load(leaf_id)?;
    let parent =
        find_block_mut(&mut doc.blocks, parent_id).ok_or(PinkhaError::NotFound(parent_id))?;
    let mut reordered: Vec<Block> = Vec::with_capacity(parent.children.len());
    for id in &order {
        if let Some(pos) = parent.children.iter().position(|b| b.id == *id) {
            reordered.push(parent.children.remove(pos));
        }
    }
    reordered.append(&mut parent.children);
    parent.children = reordered;
    repo.save(&doc)
}

/// Adds a block as a direct child of an existing block (nested blocks) and persists.
pub fn add_child_block(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    parent_id: Uuid,
    content: BlockContent,
) -> Result<Block, PinkhaError> {
    let repo = uow.leaves();
    let mut doc = repo.load(leaf_id)?;
    let parent =
        find_block_mut(&mut doc.blocks, parent_id).ok_or(PinkhaError::NotFound(parent_id))?;
    let child = Block::new(content);
    parent.children.push(child.clone());
    repo.save(&doc)?;
    Ok(child)
}

/// Moves a block to a new parent (`None` = leaf root).
///
/// Returns `InvalidOperation` when `block_id == new_parent_id`.
pub fn move_block(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    block_id: Uuid,
    new_parent_id: Option<Uuid>,
) -> Result<(), PinkhaError> {
    if new_parent_id == Some(block_id) {
        return Err(PinkhaError::InvalidOperation(
            "cannot move a block into itself".to_string(),
        ));
    }
    let repo = uow.leaves();
    let mut doc = repo.load(leaf_id)?;
    let block = extract_block(&mut doc.blocks, block_id).ok_or(PinkhaError::NotFound(block_id))?;
    match new_parent_id {
        None => doc.blocks.push(block),
        Some(parent_id) => {
            let parent = find_block_mut(&mut doc.blocks, parent_id)
                .ok_or(PinkhaError::NotFound(parent_id))?;
            parent.children.push(block);
        }
    }
    repo.save(&doc)
}

/// Indents a block: moves it under the previous sibling at the same level
/// (becomes the last child of that sibling).
///
/// Returns `InvalidOperation` when the block is the first in its sibling list
/// (no previous sibling to attach to) — there's nothing meaningful to indent
/// it under. Returns `NotFound` if the block is unknown.
pub fn indent_block(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    block_id: Uuid,
) -> Result<(), PinkhaError> {
    let repo = uow.leaves();
    let mut doc = repo.load(leaf_id)?;
    indent_in_siblings(&mut doc.blocks, block_id)?;
    repo.save(&doc)
}

/// Walks the tree looking for `block_id` among siblings (recursively) and
/// performs the indent in place. Returns `Ok` on success, `NotFound` if not
/// in this subtree, or `InvalidOperation` when `block_id` is the first child
/// of its container.
fn indent_in_siblings(siblings: &mut Vec<Block>, block_id: Uuid) -> Result<(), PinkhaError> {
    if let Some(pos) = siblings.iter().position(|b| b.id == block_id) {
        if pos == 0 {
            return Err(PinkhaError::InvalidOperation(
                "cannot indent the first block of its level".to_string(),
            ));
        }
        let block = siblings.remove(pos);
        siblings[pos - 1].children.push(block);
        return Ok(());
    }
    for sibling in siblings.iter_mut() {
        match indent_in_siblings(&mut sibling.children, block_id) {
            Ok(()) => return Ok(()),
            Err(PinkhaError::NotFound(_)) => continue,
            Err(e) => return Err(e),
        }
    }
    Err(PinkhaError::NotFound(block_id))
}

/// Outdents a block: moves it out of its current parent to the grandparent
/// level, inserted right after the former parent (preserving reading order).
///
/// Returns `InvalidOperation` when the block is already at the leaf root
/// (nothing to outdent into). Returns `NotFound` if the block is unknown.
pub fn outdent_block(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    block_id: Uuid,
) -> Result<(), PinkhaError> {
    let repo = uow.leaves();
    let mut doc = repo.load(leaf_id)?;
    if doc.blocks.iter().any(|b| b.id == block_id) {
        return Err(PinkhaError::InvalidOperation(
            "block is already at the root level".to_string(),
        ));
    }
    if !outdent_in_tree(&mut doc.blocks, block_id) {
        return Err(PinkhaError::NotFound(block_id));
    }
    repo.save(&doc)
}

/// Recursively searches for `block_id` among the children of any block in
/// `siblings`. When found, removes it from that child list and reinserts it
/// in `siblings` directly after the block that owned it. Returns `true` if
/// the operation succeeded somewhere in this subtree.
fn outdent_in_tree(siblings: &mut Vec<Block>, block_id: Uuid) -> bool {
    for parent_pos in 0..siblings.len() {
        if let Some(child_pos) = siblings[parent_pos]
            .children
            .iter()
            .position(|c| c.id == block_id)
        {
            let block = siblings[parent_pos].children.remove(child_pos);
            siblings.insert(parent_pos + 1, block);
            return true;
        }
        if outdent_in_tree(&mut siblings[parent_pos].children, block_id) {
            return true;
        }
    }
    false
}

// ── Internal helpers ──────────────────────────────────────────────────────────

/// Re-inserts a whole block subtree at `index` under `parent_id`
/// (`None` = top level), preserving its ids, attributes and children.
///
/// This is the inverse of [`delete_block`], which removes a block *and its
/// entire subtree*. `add_block` cannot express that: it appends a bare
/// `BlockContent` at the root, dropping nesting, colour, background colour
/// and writing direction — so undoing the deletion of a styled, indented
/// block used to bring it back flat and unstyled, and persist that.
///
/// Ids are preserved rather than regenerated. The delete freed them, and
/// keeping them stable means the caller's snapshots and focus targets stay
/// valid across undo/redo cycles. Re-inserting an id that is still present
/// is rejected — that would corrupt the tree with duplicates.
pub fn insert_block_tree(
    uow: &dyn UnitOfWork,
    leaf_id: Uuid,
    block: Block,
    parent_id: Option<Uuid>,
    index: usize,
) -> Result<(), PinkhaError> {
    let repo = uow.leaves();
    let mut doc = repo.load(leaf_id)?;

    if contains_any_id(&doc.blocks, &block) {
        return Err(PinkhaError::InvalidOperation(format!(
            "block {} already exists in leaf {leaf_id}",
            block.id
        )));
    }

    let siblings = match parent_id {
        None => &mut doc.blocks,
        Some(pid) => match find_block_mut(&mut doc.blocks, pid) {
            Some(parent) => &mut parent.children,
            None => return Err(PinkhaError::NotFound(pid)),
        },
    };
    let at = index.min(siblings.len());
    siblings.insert(at, block);
    repo.save(&doc)
}

/// Whether any id in `candidate`'s subtree is already present in `blocks`.
fn contains_any_id(blocks: &[Block], candidate: &Block) -> bool {
    let mut ids = Vec::new();
    collect_ids(candidate, &mut ids);
    ids.iter().any(|id| find_block(blocks, *id).is_some())
}

fn collect_ids(block: &Block, out: &mut Vec<Uuid>) {
    out.push(block.id);
    for child in &block.children {
        collect_ids(child, out);
    }
}

fn find_block(blocks: &[Block], id: Uuid) -> Option<&Block> {
    for b in blocks {
        if b.id == id {
            return Some(b);
        }
        if let Some(found) = find_block(&b.children, id) {
            return Some(found);
        }
    }
    None
}

fn delete_from_tree(blocks: &mut Vec<Block>, id: Uuid) -> bool {
    let before = blocks.len();
    blocks.retain(|b| b.id != id);
    if blocks.len() < before {
        return true;
    }
    blocks
        .iter_mut()
        .any(|b| delete_from_tree(&mut b.children, id))
}

fn extract_block(blocks: &mut Vec<Block>, id: Uuid) -> Option<Block> {
    if let Some(pos) = blocks.iter().position(|b| b.id == id) {
        return Some(blocks.remove(pos));
    }
    for block in blocks.iter_mut() {
        if let Some(found) = extract_block(&mut block.children, id) {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::error::PinkhaError;
    use crate::application::repository::LeafRepository;
    use crate::application::unit_of_work::test_support::MockUnitOfWork;
    use crate::domain::leaf::InlineText;
    use crate::domain::leaf::{Leaf, LeafMeta};

    use std::collections::HashMap;
    use uuid::Uuid;

    struct MockRepo {
        docs: std::sync::Mutex<HashMap<Uuid, Leaf>>,
    }

    impl MockRepo {
        fn new() -> Self {
            Self {
                docs: std::sync::Mutex::new(HashMap::new()),
            }
        }
    }

    impl LeafRepository for MockRepo {
        fn save(&self, doc: &Leaf) -> Result<(), PinkhaError> {
            self.docs.lock().unwrap().insert(doc.id, doc.clone());
            Ok(())
        }
        fn load(&self, id: Uuid) -> Result<Leaf, PinkhaError> {
            self.docs
                .lock()
                .unwrap()
                .get(&id)
                .cloned()
                .ok_or(PinkhaError::NotFound(id))
        }
        fn list(&self) -> Result<Vec<LeafMeta>, PinkhaError> {
            Ok(self
                .docs
                .lock()
                .unwrap()
                .values()
                .map(LeafMeta::from)
                .collect())
        }
        fn delete(&self, id: Uuid) -> Result<(), PinkhaError> {
            self.docs
                .lock()
                .unwrap()
                .remove(&id)
                .map(|_| ())
                .ok_or(PinkhaError::NotFound(id))
        }
        fn move_to_shelf(
            &self,
            _leaf_id: Uuid,
            _shelf_id: Option<Uuid>,
        ) -> Result<(), PinkhaError> {
            Ok(())
        }
        fn list_by_shelf(&self, _shelf_id: Option<Uuid>) -> Result<Vec<LeafMeta>, PinkhaError> {
            self.list()
        }
    }

    fn inline(s: &str) -> Vec<InlineText> {
        vec![InlineText {
            content: s.to_string(),
            styles: vec![],
        }]
    }

    fn text_block(s: &str) -> Block {
        Block::new(BlockContent::Text(inline(s)))
    }

    /// Helper: build a doc-only `MockUnitOfWork` borrowing the given repo.
    fn leaf_uow(repo: &MockRepo) -> MockUnitOfWork<'_> {
        MockUnitOfWork::with_leaves(repo)
    }

    #[test]
    fn test_reorder_child_blocks() {
        let repo = MockRepo::new();
        let mut doc = Leaf::new(inline("Test"));
        let parent = Block::new(BlockContent::Text(inline("parent")));
        let parent_id = parent.id;
        doc.blocks.push(parent);
        repo.save(&doc).unwrap();

        let child_a = add_child_block(
            &leaf_uow(&repo),
            doc.id,
            parent_id,
            BlockContent::Text(inline("A")),
        )
        .unwrap();
        let child_b = add_child_block(
            &leaf_uow(&repo),
            doc.id,
            parent_id,
            BlockContent::Text(inline("B")),
        )
        .unwrap();
        let child_c = add_child_block(
            &leaf_uow(&repo),
            doc.id,
            parent_id,
            BlockContent::Text(inline("C")),
        )
        .unwrap();

        reorder_child_blocks(
            &leaf_uow(&repo),
            doc.id,
            parent_id,
            vec![child_c.id, child_a.id, child_b.id],
        )
        .unwrap();

        let doc = repo.load(doc.id).unwrap();
        let children = &doc.blocks[0].children;
        assert_eq!(children[0].id, child_c.id);
        assert_eq!(children[1].id, child_a.id);
        assert_eq!(children[2].id, child_b.id);
    }

    #[test]
    fn test_move_block_racine_vers_enfant() {
        let repo = MockRepo::new();
        let mut doc = Leaf::new(inline("Test"));
        let parent = text_block("parent");
        let child = text_block("à déplacer");
        let parent_id = parent.id;
        let child_id = child.id;
        doc.blocks.push(parent);
        doc.blocks.push(child);
        repo.save(&doc).unwrap();

        move_block(&leaf_uow(&repo), doc.id, child_id, Some(parent_id)).unwrap();

        let doc = repo.load(doc.id).unwrap();
        assert_eq!(doc.blocks.len(), 1);
        assert_eq!(doc.blocks[0].children.len(), 1);
        assert_eq!(doc.blocks[0].children[0].id, child_id);
    }

    #[test]
    fn test_move_block_enfant_vers_racine() {
        let repo = MockRepo::new();
        let mut doc = Leaf::new(inline("Test"));
        let mut parent = text_block("parent");
        let child = text_block("enfant");
        let child_id = child.id;
        parent.children.push(child);
        doc.blocks.push(parent);
        repo.save(&doc).unwrap();

        move_block(&leaf_uow(&repo), doc.id, child_id, None).unwrap();

        let doc = repo.load(doc.id).unwrap();
        assert_eq!(doc.blocks.len(), 2);
        assert!(doc.blocks[0].children.is_empty());
        assert_eq!(doc.blocks[1].id, child_id);
    }

    #[test]
    fn test_move_block_dans_lui_meme_erreur() {
        let repo = MockRepo::new();
        let mut doc = Leaf::new(inline("Test"));
        let block = text_block("bloc");
        let block_id = block.id;
        doc.blocks.push(block);
        repo.save(&doc).unwrap();

        let res = move_block(&leaf_uow(&repo), doc.id, block_id, Some(block_id));
        assert!(matches!(res, Err(PinkhaError::InvalidOperation(_))));
    }

    #[test]
    fn test_set_block_color_set_and_clear() {
        let repo = MockRepo::new();
        let mut doc = Leaf::new(inline("Test"));
        let block = text_block("bloc");
        let block_id = block.id;
        doc.blocks.push(block);
        repo.save(&doc).unwrap();

        set_block_color(&leaf_uow(&repo), doc.id, block_id, Some("red".into())).unwrap();
        let loaded = repo.load(doc.id).unwrap();
        assert_eq!(loaded.blocks[0].color.as_deref(), Some("red"));

        set_block_color(&leaf_uow(&repo), doc.id, block_id, None).unwrap();
        let loaded = repo.load(doc.id).unwrap();
        assert!(loaded.blocks[0].color.is_none());
    }

    #[test]
    fn test_set_block_color_on_nested_child() {
        let repo = MockRepo::new();
        let mut doc = Leaf::new(inline("Test"));
        let mut parent = text_block("parent");
        let child = text_block("enfant");
        let child_id = child.id;
        parent.children.push(child);
        doc.blocks.push(parent);
        repo.save(&doc).unwrap();

        set_block_color(&leaf_uow(&repo), doc.id, child_id, Some("blue".into())).unwrap();
        let loaded = repo.load(doc.id).unwrap();
        assert_eq!(loaded.blocks[0].children[0].color.as_deref(), Some("blue"));
        // The parent itself is untouched.
        assert!(loaded.blocks[0].color.is_none());
    }

    #[test]
    fn test_set_block_color_unknown_block_returns_not_found() {
        let repo = MockRepo::new();
        let doc = Leaf::new(inline("Test"));
        repo.save(&doc).unwrap();
        let unknown = Uuid::new_v4();
        let res = set_block_color(&leaf_uow(&repo), doc.id, unknown, Some("red".into()));
        assert!(matches!(res, Err(PinkhaError::NotFound(_))));
    }

    // ── indent / outdent ──────────────────────────────────────────────────

    #[test]
    fn test_indent_moves_block_under_previous_sibling() {
        let repo = MockRepo::new();
        let mut doc = Leaf::new(inline("Test"));
        let a = text_block("A");
        let b = text_block("B");
        let b_id = b.id;
        doc.blocks.push(a);
        doc.blocks.push(b);
        repo.save(&doc).unwrap();

        indent_block(&leaf_uow(&repo), doc.id, b_id).unwrap();

        let loaded = repo.load(doc.id).unwrap();
        assert_eq!(loaded.blocks.len(), 1);
        assert_eq!(loaded.blocks[0].children.len(), 1);
        assert_eq!(loaded.blocks[0].children[0].id, b_id);
    }

    #[test]
    fn test_indent_first_block_fails() {
        let repo = MockRepo::new();
        let mut doc = Leaf::new(inline("Test"));
        let a = text_block("A");
        let a_id = a.id;
        doc.blocks.push(a);
        repo.save(&doc).unwrap();

        let res = indent_block(&leaf_uow(&repo), doc.id, a_id);
        assert!(matches!(res, Err(PinkhaError::InvalidOperation(_))));
    }

    #[test]
    fn test_indent_works_inside_nested_subtree() {
        // [parent]
        //   ├─ child1
        //   └─ child2  ← indent child2 under child1
        let repo = MockRepo::new();
        let mut doc = Leaf::new(inline("Test"));
        let mut parent = text_block("parent");
        let child1 = text_block("child1");
        let child2 = text_block("child2");
        let child2_id = child2.id;
        parent.children.push(child1);
        parent.children.push(child2);
        doc.blocks.push(parent);
        repo.save(&doc).unwrap();

        indent_block(&leaf_uow(&repo), doc.id, child2_id).unwrap();

        let loaded = repo.load(doc.id).unwrap();
        assert_eq!(loaded.blocks[0].children.len(), 1);
        assert_eq!(loaded.blocks[0].children[0].children[0].id, child2_id);
    }

    #[test]
    fn test_outdent_moves_block_to_grandparent_after_parent() {
        // parent
        //   └─ child  ← outdent
        // → parent, child (sibling, right after)
        let repo = MockRepo::new();
        let mut doc = Leaf::new(inline("Test"));
        let mut parent = text_block("parent");
        let child = text_block("child");
        let child_id = child.id;
        parent.children.push(child);
        doc.blocks.push(parent);
        repo.save(&doc).unwrap();

        outdent_block(&leaf_uow(&repo), doc.id, child_id).unwrap();

        let loaded = repo.load(doc.id).unwrap();
        assert_eq!(loaded.blocks.len(), 2);
        assert!(loaded.blocks[0].children.is_empty());
        assert_eq!(loaded.blocks[1].id, child_id);
    }

    #[test]
    fn test_outdent_root_block_fails() {
        let repo = MockRepo::new();
        let mut doc = Leaf::new(inline("Test"));
        let a = text_block("A");
        let a_id = a.id;
        doc.blocks.push(a);
        repo.save(&doc).unwrap();

        let res = outdent_block(&leaf_uow(&repo), doc.id, a_id);
        assert!(matches!(res, Err(PinkhaError::InvalidOperation(_))));
    }

    // ── duplicate ─────────────────────────────────────────────────────────

    #[test]
    fn test_duplicate_root_block_inserts_clone_right_after() {
        let repo = MockRepo::new();
        let mut doc = Leaf::new(inline("Test"));
        let a = text_block("A");
        let b = text_block("B");
        let a_id = a.id;
        let b_id = b.id;
        doc.blocks.push(a);
        doc.blocks.push(b);
        repo.save(&doc).unwrap();

        let new_id = duplicate_block(&leaf_uow(&repo), doc.id, a_id).unwrap();

        let loaded = repo.load(doc.id).unwrap();
        assert_eq!(loaded.blocks.len(), 3);
        assert_eq!(loaded.blocks[0].id, a_id);
        assert_eq!(loaded.blocks[1].id, new_id);
        assert_eq!(loaded.blocks[2].id, b_id);
        // Clone gets a fresh UUID — not equal to the original.
        assert_ne!(new_id, a_id);
    }

    #[test]
    fn test_duplicate_preserves_content_and_color() {
        let repo = MockRepo::new();
        let mut doc = Leaf::new(inline("Test"));
        let mut a = text_block("hello");
        a.color = Some("red".into());
        let a_id = a.id;
        doc.blocks.push(a);
        repo.save(&doc).unwrap();

        let new_id = duplicate_block(&leaf_uow(&repo), doc.id, a_id).unwrap();

        let loaded = repo.load(doc.id).unwrap();
        let clone = loaded.blocks.iter().find(|b| b.id == new_id).unwrap();
        assert_eq!(clone.color.as_deref(), Some("red"));
        match &clone.content {
            BlockContent::Text(spans) => {
                assert_eq!(spans[0].content, "hello");
            }
            _ => panic!("clone content variant changed"),
        }
    }

    #[test]
    fn test_duplicate_deep_clones_children_with_fresh_ids() {
        let repo = MockRepo::new();
        let mut doc = Leaf::new(inline("Test"));
        let mut parent = text_block("parent");
        let child = text_block("child");
        let child_id = child.id;
        parent.children.push(child);
        let parent_id = parent.id;
        doc.blocks.push(parent);
        repo.save(&doc).unwrap();

        let new_id = duplicate_block(&leaf_uow(&repo), doc.id, parent_id).unwrap();

        let loaded = repo.load(doc.id).unwrap();
        let clone = loaded.blocks.iter().find(|b| b.id == new_id).unwrap();
        assert_eq!(clone.children.len(), 1);
        // Child of the clone has a fresh UUID — not equal to the original child.
        assert_ne!(clone.children[0].id, child_id);
    }

    #[test]
    fn test_duplicate_nested_block_inserts_at_same_level() {
        // parent
        //   ├─ child1  ← duplicate this
        //   └─ child2
        // → parent.children = [child1, clone, child2]
        let repo = MockRepo::new();
        let mut doc = Leaf::new(inline("Test"));
        let mut parent = text_block("parent");
        let child1 = text_block("c1");
        let child2 = text_block("c2");
        let c1_id = child1.id;
        let c2_id = child2.id;
        parent.children.push(child1);
        parent.children.push(child2);
        doc.blocks.push(parent);
        repo.save(&doc).unwrap();

        let new_id = duplicate_block(&leaf_uow(&repo), doc.id, c1_id).unwrap();

        let loaded = repo.load(doc.id).unwrap();
        let kids = &loaded.blocks[0].children;
        assert_eq!(kids.len(), 3);
        assert_eq!(kids[0].id, c1_id);
        assert_eq!(kids[1].id, new_id);
        assert_eq!(kids[2].id, c2_id);
    }

    #[test]
    fn test_duplicate_unknown_block_returns_not_found() {
        let repo = MockRepo::new();
        let doc = Leaf::new(inline("Test"));
        repo.save(&doc).unwrap();
        let unknown = Uuid::new_v4();
        let res = duplicate_block(&leaf_uow(&repo), doc.id, unknown);
        assert!(matches!(res, Err(PinkhaError::NotFound(_))));
    }

    #[test]
    fn test_outdent_keeps_reading_order_with_sibling_after_parent() {
        // root
        //   ├─ parent
        //   │    └─ child  ← outdent
        //   └─ z
        // → root.children = [parent, child, z]
        let repo = MockRepo::new();
        let mut doc = Leaf::new(inline("Test"));
        let mut parent = text_block("parent");
        let child = text_block("child");
        let child_id = child.id;
        parent.children.push(child);
        let z = text_block("z");
        let z_id = z.id;
        doc.blocks.push(parent);
        doc.blocks.push(z);
        repo.save(&doc).unwrap();

        outdent_block(&leaf_uow(&repo), doc.id, child_id).unwrap();

        let loaded = repo.load(doc.id).unwrap();
        assert_eq!(loaded.blocks.len(), 3);
        assert_eq!(loaded.blocks[1].id, child_id);
        assert_eq!(loaded.blocks[2].id, z_id);
    }
    /// A deleted subtree comes back with its nesting, attributes and
    /// children intact — the whole point of the API, and what `add_block`
    /// could not express.
    #[test]
    fn insert_block_tree_restores_nesting_and_attributes() {
        let repo = MockRepo::new();
        let doc = Leaf::new(vec![]);
        let leaf_id = doc.id;
        repo.save(&doc).unwrap();
        let uow = leaf_uow(&repo);

        // parent → child, parent styled and RTL
        let child = Block::new(BlockContent::Text(vec![]));
        let child_id = child.id;
        let mut parent = Block::new(BlockContent::Text(vec![]));
        parent.color = Some("red".into());
        parent.background_color = Some("yellow".into());
        parent.text_direction = Some("rtl".into());
        parent.children.push(child);
        let parent_id = parent.id;

        insert_block_tree(&uow, leaf_id, parent, None, 0).unwrap();

        let loaded = repo.load(leaf_id).unwrap();
        assert_eq!(loaded.blocks.len(), 1);
        let restored = &loaded.blocks[0];
        assert_eq!(restored.id, parent_id, "ids are preserved, not regenerated");
        assert_eq!(restored.color.as_deref(), Some("red"));
        assert_eq!(restored.background_color.as_deref(), Some("yellow"));
        assert_eq!(restored.text_direction.as_deref(), Some("rtl"));
        assert_eq!(restored.children.len(), 1, "the subtree came back");
        assert_eq!(restored.children[0].id, child_id);
    }

    #[test]
    fn insert_block_tree_honours_index_and_parent() {
        let repo = MockRepo::new();
        let mut doc = Leaf::new(vec![]);
        let host = Block::new(BlockContent::Text(vec![]));
        let host_id = host.id;
        doc.blocks.push(host);
        let leaf_id = doc.id;
        repo.save(&doc).unwrap();
        let uow = leaf_uow(&repo);

        let nested = Block::new(BlockContent::Text(vec![]));
        let nested_id = nested.id;
        insert_block_tree(&uow, leaf_id, nested, Some(host_id), 0).unwrap();

        let loaded = repo.load(leaf_id).unwrap();
        assert_eq!(loaded.blocks[0].children[0].id, nested_id);
    }

    /// Re-inserting an id that still exists would corrupt the tree with
    /// duplicates, so it is refused rather than silently accepted.
    #[test]
    fn insert_block_tree_rejects_duplicate_ids() {
        let repo = MockRepo::new();
        let mut doc = Leaf::new(vec![]);
        let existing = Block::new(BlockContent::Text(vec![]));
        let clash = existing.clone();
        doc.blocks.push(existing);
        let leaf_id = doc.id;
        repo.save(&doc).unwrap();
        let uow = leaf_uow(&repo);

        assert!(matches!(
            insert_block_tree(&uow, leaf_id, clash, None, 0),
            Err(PinkhaError::InvalidOperation(_))
        ));
    }

    #[test]
    fn insert_block_tree_unknown_parent_is_not_found() {
        let repo = MockRepo::new();
        let doc = Leaf::new(vec![]);
        let leaf_id = doc.id;
        repo.save(&doc).unwrap();
        let uow = leaf_uow(&repo);

        let orphan = Block::new(BlockContent::Text(vec![]));
        assert!(matches!(
            insert_block_tree(&uow, leaf_id, orphan, Some(Uuid::new_v4()), 0),
            Err(PinkhaError::NotFound(_))
        ));
    }
}
