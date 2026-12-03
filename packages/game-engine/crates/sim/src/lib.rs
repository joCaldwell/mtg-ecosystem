//! Finite Commander simulation, public-view policy, analytics and bounded search.
// Doctests belong to mtg-core alone; rustdoc's collection pass skips this crate.
#![cfg(not(doctest))]
pub mod mana_spend;
mod search_candidates;
mod search_jobs;
mod search_policy;
#[cfg(test)]
mod search_roots;
mod search_sampler;

/// Bounded host search over permitted views: candidate plans, sampled worlds,
/// rollouts and deterministic report replay. Rules stay inside opaque core.
pub mod search {
    pub use crate::search_candidates::{ActionPlan, Candidate, CandidateSet, TargetPlan};
    pub use crate::search_jobs::{
        Cancellation, CandidateAggregate, RootTimings, SearchReport, SearchRequest, TrialCounts,
        TrialOutcome, TrialResult, TrialTimings, WorldSpec, WorldTimings, replay_report, run,
        run_cancellable,
    };
    pub use crate::search_sampler::propose;
}

pub mod analytics;
#[cfg(test)]
mod coverage_cli;
pub mod events;
pub mod paired;
pub mod play;
pub mod pods;
pub mod policy;
#[cfg(test)]
mod smoke;

/// Build identity for native consumers using this simulation library.
pub static SIM_BUILD: std::sync::LazyLock<mtg_core::BuildIdentity> =
    std::sync::LazyLock::new(|| {
        let (id, profile, opt_level, debug, debug_assertions, target, rustflags, rustc) =
            mtg_build_id::fields();
        mtg_core::BuildIdentity {
            id,
            profile,
            opt_level,
            debug,
            debug_assertions,
            target,
            rustflags,
            rustc,
        }
    });

#[cfg(test)]
static BUILD: std::sync::LazyLock<mtg_core::BuildIdentity> =
    std::sync::LazyLock::new(|| *SIM_BUILD);
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_debug_assertions_match_the_target_configuration() {
        assert_eq!(BUILD.debug_assertions, cfg!(debug_assertions).to_string());
    }
}
