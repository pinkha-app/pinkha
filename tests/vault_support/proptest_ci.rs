//! How the vault property tests draw their cases.
//!
//! - **In CI** (`CI` set): a fixed seed, so a red check can only come from
//!   the change under test, and a rerun replays the same cases.
//! - **On a developer's machine**: a random seed, so new cases keep being
//!   explored.
//! - `PROPTEST_RNG_SEED` and `PROPTEST_CASES` override both.
//!
//! Each failure found is kept in the test's `.proptest-regressions` file
//! and replayed first, on every run, forever.

use proptest::test_runner::{Config, RngSeed};

/// The seed of every CI run of the vault property tests.
pub const CI_SEED: u64 = 0x5049_4E4B_4841;

/// A proptest configuration with `cases` cases unless `PROPTEST_CASES` says
/// otherwise.
pub fn config(cases: u32) -> Config {
    let mut config = Config::default();
    if std::env::var_os("PROPTEST_CASES").is_none() {
        config.cases = cases;
    }
    if std::env::var_os("CI").is_some() && std::env::var_os("PROPTEST_RNG_SEED").is_none() {
        config.rng_seed = RngSeed::Fixed(CI_SEED);
    }
    config
}
