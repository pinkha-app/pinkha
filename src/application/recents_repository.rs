use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::domain::recents::{ReadingPlace, Recents};

/// Where the Recents tab is kept between launches.
///
/// It belongs to one device and one library: never in a leaf, a book, or a
/// vault's files, and not in the library's own database either — restoring
/// a backup replaces that one, and the reader's open leaves with it.
pub trait RecentsRepository: Send + Sync {
    /// Every group with its cards, repaired if need be
    /// ([`Recents::restored`]); a lone main group the first time.
    fn load(&self) -> Result<Recents, PinkhaError>;

    fn save(&self, recents: &Recents) -> Result<(), PinkhaError>;

    /// Notes one place, without rewriting the rest: it happens each time
    /// reading pauses. A card closed meanwhile is not an error.
    fn save_place(
        &self,
        card_id: Uuid,
        leaf_id: Uuid,
        place: Option<&ReadingPlace>,
    ) -> Result<(), PinkhaError>;
}
