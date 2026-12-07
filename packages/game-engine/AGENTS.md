# Engine development

Kind: Agent rules.

Owns the Rust contracts, compiler, core, env and simulator crates (`game-server`
and `oracle-parser` have separate manuals). Read the
[foundation plan](../../docs/game-engine-rework.md),
[architecture](../../docs/game-engine-architecture.md) and
[development guide](../../docs/game-engine-development.md) before editing.

- Lower complete exact archived source or reject with positive and negative
  tests; never change an expected rules outcome without source/rules review.
  Follow the [work rules](../../docs/game-engine-rework.md#work-rules).
- Outside `core/src/engine/api/game.rs`, every `impl RulesTxn` method must be an
  `#[inline]` wrapper over a same-module free function (codegen-unit isolation):
  write full bodies, then run `sh scripts/rulestxn-split.sh` (using `splits.txt`);
  the structure check rejects unconverted methods.
- Rust IR types own executable contracts ([IR and build identity](../../docs/game-engine-architecture.md#ir-and-build-identity)).
  New resolving effects use [Kernel IR](../../docs/game-engine-architecture.md#kernel-ir),
  checked verb signatures and the shared evaluator; review executor qualification,
  derived [tiers](../../docs/game-engine-architecture.md#derived-capability-tiers),
  capabilities and exhaustive enum matches.
- Preserve [runtime invariants](../../docs/game-engine-architecture.md#runtime-invariants),
  including the core import boundary and capacity faults.
- Place tests per [test topology](../../docs/game-engine-development.md#engine-test-topology),
  compile whole archives via [frozen-input compile](../../docs/game-engine-architecture.md#frozen-input-compile),
  and iterate/gate per [development](../../docs/game-engine-development.md#inner-loop-and-one-gate).
