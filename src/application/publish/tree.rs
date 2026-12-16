//! The sub-pages of a leaf, in the order they are published.

use std::collections::HashSet;

use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::application::unit_of_work::UnitOfWork;
use crate::domain::leaf::{Block, BlockContent};

/// Every sub-page under `root` — the `Leaf { id }` blocks, at any depth of
/// the block tree and of the sub-page tree — **children first**: a page
/// comes after every page it links to, so its links exist when it is
/// rendered. `root` itself is not in the list.
///
/// A sub-page reached twice is listed once; a cycle (a sub-page that holds
/// one of its ancestors) is cut; a sub-page that no longer exists, or is in
/// the compost, is skipped.
pub fn subpages_children_first(uow: &dyn UnitOfWork, root: Uuid) -> Result<Vec<Uuid>, PinkhaError> {
    let mut order = Vec::new();
    let mut seen = HashSet::from([root]);
    visit(uow, root, &mut seen, &mut order)?;
    Ok(order)
}

/// Lists `leaf`'s sub-pages after their own; false when `leaf` is gone.
fn visit(
    uow: &dyn UnitOfWork,
    leaf: Uuid,
    seen: &mut HashSet<Uuid>,
    order: &mut Vec<Uuid>,
) -> Result<bool, PinkhaError> {
    let blocks = match uow.leaves().load(leaf) {
        Ok(loaded) => loaded.blocks,
        Err(PinkhaError::NotFound(_)) => return Ok(false),
        Err(error) => return Err(error),
    };
    let mut children = Vec::new();
    collect(&blocks, &mut children);
    for child in children {
        if seen.insert(child) && visit(uow, child, seen, order)? {
            order.push(child);
        }
    }
    Ok(true)
}

fn collect(blocks: &[Block], out: &mut Vec<Uuid>) {
    for block in blocks {
        if let BlockContent::Leaf { id } = block.content {
            out.push(id);
        }
        collect(&block.children, out);
    }
}
