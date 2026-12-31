//! Links to a place in a leaf, and PDF files, on the [`PinkhaApi`] facade.

use crate::application::unit_of_work::UnitOfWork;
use crate::domain::place::{self, LeafLink};
use crate::domain::{pdf, video};

use super::validation::{parse_uuid, to_json};
use super::{LeafLinkFfi, PinkhaApi, PinkhaError};

/// Where a link to a leaf leads; `None` for any other URL.
pub fn leaf_link(url: String) -> Option<LeafLinkFfi> {
    let link = LeafLink::parse(&url)?;
    let is_named = link.place.is_some() && link.reference().is_none();
    Some(LeafLinkFfi {
        leaf_id: link.leaf.map(|id| id.to_string()),
        heading: is_named.then(|| {
            LeafLink {
                leaf: None,
                ..link.clone()
            }
            .title("")
        }),
        place: link.place,
    })
}

/// The URL of a link to the heading that reads `words`.
pub fn link_to_heading(leaf_id: String, words: String) -> Result<String, PinkhaError> {
    Ok(place::link_to_heading(parse_uuid(&leaf_id)?, &words).url())
}

/// The name a PDF is shown under, from its file's.
pub fn pdf_title(file: String) -> String {
    pdf::title(&file).to_string()
}

/// The file name a PDF is kept under, from the one it came with.
pub fn fresh_pdf_name(original: String) -> String {
    pdf::fresh_name(&original)
}

/// The name a video is shown under, from its file's.
pub fn video_title(file: String) -> String {
    video::title(&file).to_string()
}

/// The file name a video is kept under, from the one it came with.
pub fn fresh_video_name(original: String) -> String {
    video::fresh_name(&original)
}

impl PinkhaApi {
    /// The blocks a link's place holds, as JSON: a heading and all that is
    /// under it, or one block. Empty when there is no such place.
    pub fn leaf_section_json(&self, leaf_id: String, place: String) -> Result<String, PinkhaError> {
        let leaf = self.uow().leaves().load(parse_uuid(&leaf_id)?)?;
        let blocks = place::section(&leaf.blocks, leaf.id, &place);
        to_json(&blocks)
    }
}
