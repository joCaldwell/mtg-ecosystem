#!/bin/sh
# Keeps the core engine's RulesTxn methods thin so codegen units stay small.
# Every full-body `impl RulesTxn` method outside engine/api/game.rs becomes an
# #[inline] wrapper over a same-module free function, and the methods listed in
# scripts/rulestxn-split/splits.txt move into their generated child modules.
# Idempotent: rerun it after adding RulesTxn methods or porting a lane.
#
#   sh scripts/rulestxn-split.sh          rewrite in place, then cargo fmt
#   sh scripts/rulestxn-split.sh --check  list files that would change; exit 1 if any
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
if [ -z "${RULESTXN_SPLIT_ENV:-}" ]; then
    RULESTXN_SPLIT_ENV=1 exec sh "$root/scripts/engine-env.sh" sh "$0" "$@"
fi
check=
case "${1:-}" in
    '') ;;
    --check) check=--check ;;
    *) echo 'usage: sh scripts/rulestxn-split.sh [--check]' >&2; exit 2 ;;
esac
tool_target="${CARGO_TARGET_DIR:-$root/target}/rulestxn-split"
cargo build --quiet --release --locked --manifest-path "$root/scripts/rulestxn-split/Cargo.toml" --target-dir "$tool_target"
engine="$root/packages/game-engine/crates/core/src/engine"
status=0
"$tool_target/release/rulestxn-split" $check "$engine" "$root/scripts/rulestxn-split/splits.txt" || status=$?
if [ -z "$check" ] && [ "$status" -eq 0 ]; then
    cd "$root" && cargo fmt --all
fi
exit "$status"
