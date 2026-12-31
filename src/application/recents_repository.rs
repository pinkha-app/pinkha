use uuid::Uuid;

use crate::application::error::PinkhaError;
use crate::domain::recents::{ReadingPlace, Recents};

/// Where the Recents tab is kept between launches.
///
/// Each device keeps its own store, per library: not in the library's own
/// database — restoring a backup replaces that one, and the reader's open
/// leaves with it. What the other devices show reaches it through
/// [`crate::application::mirror_use_cases`], never by sharing this store.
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
