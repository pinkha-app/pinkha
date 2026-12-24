//! The tags of the library, and the leaves behind each.

use std::collections::HashSet;

use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::application::unit_of_work::UnitOfWork;
use crate::domain::leaf::LeafMeta;
use crate::domain::tag::{self, TagCount};

/// Every tag, parents of nested ones included, by name.
pub fn list_tags(uow: &dyn UnitOfWork) -> Result<Vec<TagCount>, PinkhaError> {
    let tags: Vec<Vec<String>> = uow
        .leaves()
        .tags_by_leaf()?
        .into_iter()
        .map(|(_, tags)| tags)
        .collect();
    Ok(tag::count(&tags))
}

/// The leaves that have `name` or a tag nested in it, in the library's order.
pub fn leaves_with_tag(uow: &dyn UnitOfWork, name: &str) -> Result<Vec<LeafMeta>, PinkhaError> {
    let repo = uow.leaves();
    let tagged: HashSet<Uuid> = repo
        .tags_by_leaf()?
        .into_iter()
        .filter(|(_, tags)| tags.iter().any(|tag| tag::is_within(tag, name)))
        .map(|(id, _)| id)
        .collect();
    Ok(repo
        .list()?
        .into_iter()
        .filter(|meta| tagged.contains(&meta.id))
        .collect())
}
