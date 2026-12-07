# Engine development

Kind: Agent rules.

This package owns the Rust contracts, compiler, core and simulator; server and
parser have their own manuals. Read the [foundation plan](../../docs/game-engine-rework.md),
[architecture](../../docs/game-engine-architecture.md) (invariants, pipeline,
code map) and [development](../../docs/game-engine-development.md) (environment,
checks, publication) before edits. Current support is what the code and its
tests admit; no document lists it.

- Lower complete exact archived source or reject, with positive and rejection
  tests; never bless a changed expected outcome without source/rules review.
  Build general composable primitives per the
  [work rules](../../docs/game-engine-rework.md#work-rules).
- Outside `core/src/engine/api/game.rs`, `impl RulesTxn` methods are `#[inline]`
  wrappers over same-module free functions (codegen-unit isolation): write full
  bodies, then run `sh scripts/rulestxn-split.sh` (its `splits.txt` maps methods
  into split child modules); the structure check rejects unconverted methods.
- Rust IR types own executable contracts
  ([IR and build identity](../../docs/game-engine-architecture.md#ir-and-build-identity)).
- A new resolving effect is a [Kernel IR](../../docs/game-engine-architecture.md#kernel-ir)
  node using a checked verb signature and the shared evaluator. Extend the
  operand algebra when the complete source semantics require it.
- Profiles are admission data over shared rules and capacities; hosting, search
  and analytics need the derived [tier](../../docs/game-engine-architecture.md#derived-capability-tiers).
  New operations require reviewing executor qualification, capabilities and
  exhaustive enum variants.
- Preserve the [runtime invariants](../../docs/game-engine-architecture.md#runtime-invariants),
  including the core import boundary and capacity faults.
- Put rules assertions in `rules`, the journal corpus in `recovery`, frozen-source
  witnesses in `cards` and server integration in `host`
  ([test topology](../../docs/game-engine-development.md#engine-test-topology)).
- Compile whole archives through the [frozen-input command](../../docs/game-engine-architecture.md#frozen-input-compile).
- Iterate and gate per [development](../../docs/game-engine-development.md#inner-loop-and-one-gate).
