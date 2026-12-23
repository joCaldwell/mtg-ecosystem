#!/bin/sh
# Incremental edit loop in this worktree's own target (engine-cache.py path),
# on the same dev/test profile and feature shape as check:engine and the gate,
# so it reuses their artifacts. A selection that builds mtg-core gets
# `--features mtg-core/testkit`; a contracts/compiler/oracle-ast-only selection
# never compiles core and cannot name its feature.
# https://doc.rust-lang.org/cargo/reference/build-cache.html
set -eu

if [ "${1:-}" = --verbose ] || [ "${1:-}" = -v ]; then
    export MTG_VERBOSE=1
    shift
fi

case ${1:-} in
    check|build|test|clippy) action=$1; shift ;;
    *) echo 'Usage: npm run engine:dev -- [--verbose] {check|build|test|clippy} [CARGO_ARGS...]' >&2; exit 2 ;;
esac

core=no
packages=0
tests=0
unique_tests=0
other_target=no
has_features=no
previous=
for arg in "$@"; do
    [ "$arg" = -- ] && break
    package=
    test_name=
    case $previous in
        -p|--package) package=$arg ;;
        --test) test_name=$arg ;;
        -F|--features) has_features=yes ;;
    esac
    case $arg in
        -v|-vv|-vvv|--verbose) export MTG_VERBOSE=1 ;;
        --package=*) package=${arg#--package=} ;;
        -p?*) package=${arg#-p} ;;
        --test=*) test_name=${arg#--test=} ;;
        --features=*|-F?*|--no-default-features|--all-features) has_features=yes ;;
        --workspace) core=yes ;;
        --lib|--bins|--bin|--bin=*|--examples|--example|--example=*|--benches|--bench|--bench=*|--all-targets|--tests|--doc) other_target=yes ;;
    esac
    if [ -n "$package" ]; then
        packages=$((packages + 1))
        case $package in mtg-contracts|mtg-compiler|mtg-oracle-ast) ;; *) core=yes ;; esac
    fi
    if [ -n "$test_name" ]; then
        tests=$((tests + 1))
        case $test_name in
            cards|rules|recovery|host|printed_decoder) unique_tests=$((unique_tests + 1)) ;;
        esac
    fi
    previous=$arg
done
# A single `-p <pkg>` build drops features enabled by other workspace members
# (axum's serde_core/default, numpy's num-integer/default, jsonschema's
# regex-automata, pyo3/tokio's syn), causing a full engine recompile vs the gate.
# When targeting a unique integration test binary without custom feature flags,
# `--workspace` builds only that binary with the unified workspace feature graph.
if [ "$packages" -eq 1 ] && [ "$tests" -gt 0 ] && [ "$tests" -eq "$unique_tests" ] && [ "$other_target" = no ] && [ "$has_features" = no ]; then
    core=yes
    skip_next=no
    after_dash=no
    # Strip `-p <pkg>` / `--package <pkg>` / `--package=<pkg>` and prepend `--workspace`.
    # Preserve exact argument boundaries via positional rebuild.
    n=$#
    i=0
    while [ "$i" -lt "$n" ]; do
        arg=$1
        shift
        i=$((i + 1))
        if [ "$after_dash" = yes ]; then
            set -- "$@" "$arg"
            continue
        fi
        if [ "$skip_next" = yes ]; then
            skip_next=no
            continue
        fi
        case $arg in
            --) after_dash=yes; set -- "$@" "$arg" ;;
            -p|--package) skip_next=yes ;;
            --package=*|-p?*) ;;
            *) set -- "$@" "$arg" ;;
        esac
    done
    set -- --workspace "$@"
fi
[ "$packages" -gt 0 ] || core=yes
if [ "$core" = yes ]; then
    set -- --features mtg-core/testkit "$@"
fi

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd -P)
cd "$root"
# engine-env selects the target and its lock; only commands sharing that target
# wait. Descriptor 9 holds the lock through admission, Cargo and the post-build
# prune; engine-cache.py verifies that descriptor before deleting anything.
# Prune never changes Cargo's exit status.
exec sh scripts/engine-env.sh sh -ec '
    lock=$(python3 -B scripts/engine-cache.py lock)
    mkdir -p "$(dirname -- "$lock")"
    exec 9>>"$lock"
    flock 9
    if [ "${MTG_VERBOSE:-}" = 1 ] || [ "${MTG_VERBOSE:-}" = true ]; then
        MTG_ENGINE_LOCK_FD=9 python3 -B scripts/engine-cache.py check >&2
    else
        cache_out=$(MTG_ENGINE_LOCK_FD=9 python3 -B scripts/engine-cache.py check 2>&1) || {
            printf '%s\n' "$cache_out" >&2
            exit 1
        }
    fi
    status=0
    cargo "$@" || status=$?
    MTG_ENGINE_LOCK_FD=9 python3 -B scripts/engine-cache.py prune >/dev/null || :
    exit "$status"
' engine-dev "$action" --locked "$@"
