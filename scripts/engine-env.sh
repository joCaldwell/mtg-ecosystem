#!/bin/sh
# Process-local tool selection. No installation, shell startup edits or cache cleanup.
set -eu
engine_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
engine_tools=${MTG_ENGINE_TOOLCHAIN_ROOT:-"$HOME/.local/share/mtg-ecosystem/engine-toolchains/rust1990-node26111-v1"}
if [ -d "$engine_tools/usr/bin" ]; then
    PATH="$engine_tools/usr/bin:$PATH"
    LD_LIBRARY_PATH="$engine_tools/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export PATH LD_LIBRARY_PATH
elif [ -n "${MTG_ENGINE_TOOLCHAIN_ROOT:-}" ]; then
    echo 'Engine toolchain override is unavailable: expected usr/bin beneath MTG_ENGINE_TOOLCHAIN_ROOT.' >&2
    echo 'See docs/game-engine-development.md#toolchain-setup; nothing was installed.' >&2
    exit 1
fi
# rustup proxies must not download a toolchain while probing or running a command.
RUSTUP_TOOLCHAIN=$(sed -n 's/^channel = "\([^"]*\)"/\1/p' "$engine_root/rust-toolchain.toml")
RUSTUP_AUTO_INSTALL=0
export RUSTUP_TOOLCHAIN RUSTUP_AUTO_INSTALL
engine_node=$(cat "$engine_root/.node-version")
if [ "$(node --version 2>/dev/null || true)" != "v$engine_node" ]; then
    echo "Engine commands require Node $engine_node (.node-version)." >&2
    echo 'Select existing tools with MTG_ENGINE_TOOLCHAIN_ROOT; see docs/game-engine-development.md#toolchain-setup.' >&2
    exit 1
fi
# Always pin CARGO_TARGET_DIR to this worktree's selected target/engine (while
# preserving an explicit caller override through engine-cache.py path) so plain
# `sh scripts/engine-env.sh cargo ...` never builds into a second target/debug
# cache. Fall back to $engine_root/target/engine outside a Git checkout without
# touching disk or requiring rustc.
if [ -f "$engine_root/scripts/engine-cache.py" ] &&
    engine_target=$(python3 -B "$engine_root/scripts/engine-cache.py" path 2>/dev/null); then
    CARGO_TARGET_DIR=$engine_target
    export CARGO_TARGET_DIR
elif [ -z "${CARGO_TARGET_DIR:-}" ]; then
    CARGO_TARGET_DIR="$engine_root/target/engine"
    export CARGO_TARGET_DIR
fi
# Pin PYO3_PYTHON when unset so pyo3-build-config does not emit
# cargo:rerun-if-env-changed=PATH (PATH contains this worktree's engine-bin),
# which would otherwise rebuild pyo3-ffi/pyo3/numpy/mtg-env on every worktree
# and npm-vs-cargo switch.
if [ -z "${PYO3_PYTHON:-}" ] && [ -x /usr/bin/python3 ]; then
    PYO3_PYTHON=/usr/bin/python3
    export PYO3_PYTHON
fi
# CARGO_INCREMENTAL stays unset unless chosen: Cargo profiles make dev/test/quick
# incremental and keep release (retained binaries) non-incremental.
# https://doc.rust-lang.org/cargo/reference/profiles.html#incremental
# Worktrees build concurrently. Unless CARGO_BUILD_JOBS or CARGO_MAKEFLAGS is
# explicit, every build takes tokens from one machine-wide jobserver
# (scripts/engine-jobserver.py), so a lone build uses most of the CPUs and
# concurrent builds share them: total compiler jobs, and with them peak memory,
# stay bounded. MTG_ENGINE_JOBSERVER=0, or a pool that cannot start, falls back
# to a per-build bound of a quarter of the CPUs (at least 4). Measured on 32
# threads/30 GiB: jobs 8 keeps a cold contracts/compiler test build near 5.8 GiB
# instead of 8.1 GiB.
if [ -z "${CARGO_BUILD_JOBS:-}" ] && [ -z "${CARGO_MAKEFLAGS:-}" ] && [ "${MTG_ENGINE_JOBSERVER:-1}" != 0 ] &&
    engine_jobserver=$(python3 -B "$engine_root/scripts/engine-jobserver.py" ensure 2>/dev/null); then
    CARGO_MAKEFLAGS=$engine_jobserver
    export CARGO_MAKEFLAGS
elif [ -z "${CARGO_BUILD_JOBS:-}" ] && [ -z "${CARGO_MAKEFLAGS:-}" ]; then
    engine_cpus=$(nproc 2>/dev/null || echo 4)
    CARGO_BUILD_JOBS=$((engine_cpus / 4))
    [ "$CARGO_BUILD_JOBS" -ge 4 ] || CARGO_BUILD_JOBS=4
    [ "$CARGO_BUILD_JOBS" -le "$engine_cpus" ] || CARGO_BUILD_JOBS=$engine_cpus
    export CARGO_BUILD_JOBS
fi
# The jobserver bounds CPU, not memory: scripts/engine-bin/cargo also caps how
# many building Cargo commands run machine-wide (MTG_ENGINE_BUILD_SLOTS).
case "$PATH" in
    "$engine_root/scripts/engine-bin":*) ;;
    *)
        if [ -z "${MTG_ENGINE_REAL_CARGO:-}" ] && engine_cargo=$(command -v cargo); then
            MTG_ENGINE_REAL_CARGO=$engine_cargo
            export MTG_ENGINE_REAL_CARGO
        fi
        if [ -n "${MTG_ENGINE_REAL_CARGO:-}" ]; then
            PATH="$engine_root/scripts/engine-bin:$PATH"
            export PATH
        fi
        ;;
esac
if [ -z "${npm_config_loglevel:-}" ] && [ "${MTG_VERBOSE:-}" != 1 ] && [ "${MTG_VERBOSE:-}" != true ]; then
    npm_config_loglevel=warn
    export npm_config_loglevel
fi
if [ "$#" -eq 0 ]; then
    echo 'Usage: sh scripts/engine-env.sh COMMAND [ARG ...]' >&2
    exit 2
fi
exec "$@"
