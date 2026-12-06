//! Catalog-independent structural limits. See docs/game-engine-architecture.md#capacity-faults.
pub const DAMAGE_LIMIT: usize = 2_048;
pub const EFFECT_LIMIT: usize = 256;
pub const STACK_LIMIT: usize = 262_144;
pub const TOKEN_CAPACITY: u32 = 256;
pub const TOKEN_HISTORY_LIMIT: usize = 65_536;
pub const EVENT_GROUP_LIMIT: usize = 1_024;
// CR 608.2c: passes of one "repeat this process"; the checker proves an
// uncapped repeat shrinks a library each pass, so a real game stays far below.
pub const REPEAT_LIMIT: u32 = 1_024;
// Snapshot/wipe validation only; Commander deck size is enforced by admission.
pub const OWNED_LIMIT: usize = 100;
pub(super) const EVENT_GROUP_DEPTH: u32 = 4;
// Encoded retained content + fixed view/reference overhead (all targets).
// Measured long games use <25%; boundary probe leaves 4 GiB worker headroom.
pub const HISTORY_LIMIT: usize = 768 * 1024 * 1024;
