//! The launch census of a vault (PHASE-2-VAULT-APP § 6.4, step R7).
//!
//! The classic library's `LaunchCensus` (Swift) compares each launch with
//! the previous one: a library that drops to nothing between two launches
//! is how the 2026 losses looked, and it must be noticed the same day. A
//! vault gets the same comparison, **per vault** — the key its bookmark is
//! kept under (§ 2.5) — and one verdict more: a vault the app can no longer
//! reach is never taken for an empty one.
//!
//! The decision is pure and lives here; where the previous record is kept
//! (the keychain, outside the container) stays the host's business.

/// One launch of one vault: counts only, never content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultLaunchRecord {
    /// The vault's key (§ 2.5), not its path: the path changes when the
    /// user renames the folder, the bookmark follows it.
    pub vault_key: String,
    /// False when the bookmark no longer resolves or access is refused:
    /// the counts then say nothing.
    pub reachable: bool,
    /// The marker the host keeps in its container (`.pinkha-container`):
    /// gone means the container was emptied or replaced.
    pub container_marker_found: bool,
    /// Placeholders included: a vault all in iCloud is not an empty vault.
    pub live_leaves: u32,
    pub composted_leaves: u32,
    pub live_books: u32,
    pub live_shelves: u32,
    /// How many of the live leaves are placeholders, for the diagnostics.
    pub placeholders: u32,
}

impl VaultLaunchRecord {
    /// Nothing the user can see. The compost alone does not count: a vault
    /// with nothing but its compost looks empty on every screen.
    pub fn is_empty(&self) -> bool {
        self.live_leaves == 0 && self.live_books == 0 && self.live_shelves == 0
    }
}

/// What a launch says, compared with the previous launch of the same vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultLaunchVerdict {
    /// No previous launch of this vault is known.
    FirstLaunch,
    Normal,
    /// There was something at the previous launch, there is nothing now.
    LibraryVanished,
    /// The host's container marker is gone: its content was replaced or
    /// emptied, whether the vault was full or not.
    ContainerReset,
    /// The vault cannot be reached. Not a loss, and above all not an empty
    /// vault: the app says the access is lost, and offers to choose again.
    VaultUnreachable,
}

/// The verdict, and what the host does with this launch's record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultLaunchAssessment {
    pub verdict: VaultLaunchVerdict,
    /// Worth an alert (Sentry, and a word on screen).
    pub alarming: bool,
    /// Whether this launch's record replaces the previous one. An
    /// unreachable launch does not: its counts are not a measure, and
    /// keeping them would hide a vanished vault at the next launch.
    pub remember: bool,
}

/// Compares this launch of a vault with its previous one.
///
/// Order of precedence: an unreachable vault first (its counts mean
/// nothing); then a vanished library, the loss the user suffers; then a
/// container reset, its likely cause — still reported on an empty vault,
/// because the mechanism is what we are after, not only its damage.
pub fn evaluate(
    previous: Option<&VaultLaunchRecord>,
    current: &VaultLaunchRecord,
) -> VaultLaunchAssessment {
    let verdict = if !current.reachable {
        VaultLaunchVerdict::VaultUnreachable
    } else {
        match previous.filter(|p| p.vault_key == current.vault_key) {
            None => VaultLaunchVerdict::FirstLaunch,
            Some(previous) if !previous.is_empty() && current.is_empty() => {
                VaultLaunchVerdict::LibraryVanished
            }
            Some(_) if !current.container_marker_found => VaultLaunchVerdict::ContainerReset,
            Some(_) => VaultLaunchVerdict::Normal,
        }
    };
    VaultLaunchAssessment {
        verdict,
        alarming: matches!(
            verdict,
            VaultLaunchVerdict::LibraryVanished
                | VaultLaunchVerdict::ContainerReset
                | VaultLaunchVerdict::VaultUnreachable
        ),
        remember: verdict != VaultLaunchVerdict::VaultUnreachable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(leaves: u32) -> VaultLaunchRecord {
        VaultLaunchRecord {
            vault_key: "K".to_string(),
            reachable: true,
            container_marker_found: true,
            live_leaves: leaves,
            composted_leaves: 0,
            live_books: 0,
            live_shelves: 0,
            placeholders: 0,
        }
    }

    #[test]
    fn no_previous_launch_is_a_first_launch() {
        let a = evaluate(None, &record(0));
        assert_eq!(a.verdict, VaultLaunchVerdict::FirstLaunch);
        assert!(!a.alarming && a.remember);
    }

    #[test]
    fn an_ordinary_launch_is_normal() {
        let a = evaluate(Some(&record(265)), &record(266));
        assert_eq!(a.verdict, VaultLaunchVerdict::Normal);
        assert!(!a.alarming);
    }

    #[test]
    fn a_vault_that_drops_to_nothing_has_vanished() {
        let a = evaluate(Some(&record(265)), &record(0));
        assert_eq!(a.verdict, VaultLaunchVerdict::LibraryVanished);
        assert!(a.alarming && a.remember);
        // It wins over the reset that probably caused it.
        let mut reset = record(0);
        reset.container_marker_found = false;
        assert_eq!(
            evaluate(Some(&record(265)), &reset).verdict,
            VaultLaunchVerdict::LibraryVanished
        );
    }

    #[test]
    fn placeholders_count_as_present() {
        // A restored iPhone whose vault is all in iCloud: every leaf a
        // placeholder, none downloaded. Not an empty vault.
        let mut cloud = record(265);
        cloud.placeholders = 265;
        assert_eq!(
            evaluate(Some(&record(265)), &cloud).verdict,
            VaultLaunchVerdict::Normal
        );
    }

    #[test]
    fn a_missing_container_marker_is_a_reset_even_when_empty() {
        let mut current = record(0);
        current.container_marker_found = false;
        let a = evaluate(Some(&record(0)), &current);
        assert_eq!(a.verdict, VaultLaunchVerdict::ContainerReset);
        assert!(a.alarming);
    }

    #[test]
    fn an_unreachable_vault_is_never_an_empty_one() {
        let mut lost = record(0);
        lost.reachable = false;
        let a = evaluate(Some(&record(265)), &lost);
        assert_eq!(a.verdict, VaultLaunchVerdict::VaultUnreachable);
        assert!(a.alarming);
        assert!(!a.remember, "its zero counts must not become the reference");
        assert_eq!(
            evaluate(None, &lost).verdict,
            VaultLaunchVerdict::VaultUnreachable
        );
    }

    #[test]
    fn the_census_is_kept_per_vault() {
        let mut other = record(0);
        other.vault_key = "L".to_string();
        assert_eq!(
            evaluate(Some(&record(265)), &other).verdict,
            VaultLaunchVerdict::FirstLaunch,
            "another vault's record is no reference"
        );
    }

    #[test]
    fn compost_alone_counts_as_empty() {
        let mut compost = record(0);
        compost.composted_leaves = 12;
        assert!(compost.is_empty());
        let mut book = record(0);
        book.live_books = 1;
        assert!(!book.is_empty());
        let mut shelf = record(0);
        shelf.live_shelves = 1;
        assert!(!shelf.is_empty());
    }
}
