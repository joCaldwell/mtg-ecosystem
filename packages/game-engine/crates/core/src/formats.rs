//! Single owner of mtg-core wire and persistence format versions. Every
//! producer stamps, and every admission check compares, these constants; tests
//! import them instead of repeating literals (historical-forgery literals stay
//! explicit). `formats_tests` fails when a serialized shape differs from the
//! generated `formats/*.shape` files; `npm run engine:regen` rewrites them.
//!
//! Shapes change in place until a consumer reads these formats; bump once when one appears.

/// `Game::snapshot` envelope and its complete private `State`.
pub const SNAPSHOT_VERSION: u32 = 151;
/// `Observation`, the permitted per-viewer view and decision.
pub const OBSERVATION_VERSION: u32 = 119;
/// `Game::save_work` envelope for suspended queries.
pub const WORK_VERSION: u32 = 71;
/// `SearchContext`, the permitted information set a search query returns.
pub const SEARCH_CONTEXT_VERSION: u32 = 60;
/// Search sample snapshot envelope.
pub const SAMPLE_SNAPSHOT_VERSION: u32 = 126;
/// Search capture profile.
pub const CAPTURE_VERSION: u32 = 3;
/// Search world proposal.
pub const PROPOSAL_VERSION: u32 = 1;
