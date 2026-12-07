# Engine development

Kind: Agent rules.

Read [game-engine-rework.md](../../docs/game-engine-rework.md), [game-engine-architecture.md](../../docs/game-engine-architecture.md) and [game-engine-development.md](../../docs/game-engine-development.md) before editing.

- Never change an expected rules outcome without source and Comprehensive Rules review.
- Outside `core/src/engine/api/game.rs`, every `impl RulesTxn` method must be an `#[inline]` wrapper over a same-module free function; run `sh scripts/rulestxn-split.sh` after editing `RulesTxn` methods.
- Preserve [runtime invariants](../../docs/game-engine-architecture.md#runtime-invariants), [capacity faults](../../docs/game-engine-architecture.md#capacity-faults) and [work rules](../../docs/game-engine-rework.md#work-rules).
