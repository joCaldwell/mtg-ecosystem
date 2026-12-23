//! Catalog-independent structural limits. See docs/game-engine-architecture.md#capacity-faults.
/// The live-token limits a game can have, smallest first (`RulesTables::room`).
/// Things in one event and damage at once may each reach `PER_ROOM` times it.
/// Past the last a single step can take ten seconds.
pub const ROOMS: [u32; 2] = [512, LAST_ROOM];
pub const LAST_ROOM: u32 = 1_024;
pub(super) const PER_ROOM: usize = 4;
/// Tokens a board may start with.
pub const BOARD_TOKENS: usize = 256;
pub const EFFECT_LIMIT: usize = 256;
pub const STACK_LIMIT: usize = 262_144;
pub const TOKEN_HISTORY_LIMIT: usize = 65_536;
// CR 608.2c: passes of one "repeat this process"; the checker proves an
// uncapped repeat shrinks a library each pass, so a real game stays far below.
pub const REPEAT_LIMIT: u32 = 1_024;
// Snapshot/wipe validation only; Commander deck size is enforced by admission.
pub const OWNED_LIMIT: usize = 100;
pub(super) const EVENT_GROUP_DEPTH: u32 = 4;
// Encoded retained content + fixed view/reference overhead (all targets).
// Measured long games use <25%; boundary probe leaves 4 GiB worker headroom.
pub const HISTORY_LIMIT: usize = 768 * 1024 * 1024;
