#!/bin/sh
# Incremental edit loop in this worktree's own target (engine-cache.py path),
# on the same dev/test profile and unified feature shape as check:engine and
# the gate, so every `-p <pkg>` and `--workspace` selection shares one compiled
# artifact graph without feature-flag cache splits.
# https://doc.rust-lang.org/cargo/reference/build-cache.html
set -eu

if [ "${1:-}" = --verbose ] || [ "${1:-}" = -v ]; then export MTG_VERBOSE=1; shift; fi

case ${1:-} in
    check|build|test|clippy) action=$1; shift ;;
    *) echo 'Usage: npm run engine:dev -- {check|build|test|clippy} [CARGO_ARGS...]' >&2; exit 2 ;;
esac

need_core=no
need_view=no
need_compiler=no
need_sim=no
has_exclude=no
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
        --exclude|--exclude=*) has_exclude=yes ;;
        --workspace)
            need_core=yes
            need_compiler=yes
            need_sim=yes
            ;;
        --lib|--bins|--bin|--bin=*|--examples|--example|--example=*|--benches|--bench|--bench=*|--all-targets|--tests|--doc) other_target=yes ;;
    esac
    if [ -n "$package" ]; then
        packages=$((packages + 1))
        case $package in
            mtg-de|mtg-build-id|mtg-oracle-ast|mtg-contracts) ;;
            mtg-view|mtg-observe) need_view=yes ;;
            mtg-compiler) need_compiler=yes ;;
            mtg-core|mtg-core-tests) need_core=yes ;;
            mtg-witness) need_core=yes; need_compiler=yes ;;
            mtg-sim) need_core=yes; need_compiler=yes; need_sim=yes ;;
            mtg-env|mtg-server) need_core=yes; need_sim=yes ;;
            *) need_core=yes ;;
        esac
    fi
    if [ -n "$test_name" ]; then
        tests=$((tests + 1))
        case $test_name in
            cards|rules|recovery|host|printed_decoder|declare) unique_tests=$((unique_tests + 1)) ;;
        esac
    fi
    previous=$arg
done

# When targeting unique integration test binaries without custom feature flags,
# `--workspace` builds only those binaries with the unified workspace feature graph.
if [ "$packages" -ge 1 ] && [ "$tests" -gt 0 ] && [ "$tests" -eq "$unique_tests" ] && [ "$other_target" = no ] && [ "$has_features" = no ] && [ "$has_exclude" = no ]; then
    need_core=yes
    need_compiler=yes
    need_sim=yes
    skip_next=no
    after_dash=no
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

if [ "$packages" -eq 0 ]; then
    need_core=yes
    need_compiler=yes
    need_sim=yes
fi

if [ "$has_features" = no ]; then
    feats=
    if [ "$has_exclude" = yes ]; then
        [ "$need_core" = yes ] && feats="mtg-core/testkit"
    else
        if [ "$need_sim" = yes ]; then
            feats="${feats:+$feats,}mtg-sim/testkit"
        elif [ "$need_core" = yes ]; then
            feats="${feats:+$feats,}mtg-core/testkit"
        elif [ "$need_view" = yes ]; then
            feats="${feats:+$feats,}mtg-view/test-intents"
        fi
        if [ "$need_compiler" = yes ]; then
            feats="${feats:+$feats,}mtg-compiler/frozen-witness"
        fi
    fi
    if [ -n "$feats" ]; then
        set -- --features "$feats" "$@"
    fi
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
        cache_out=$(MTG_ENGINE_LOCK_FD=9 python3 -B scripts/engine-cache.py check 2>&1) || { printf "%s\n" "$cache_out" >&2; exit 1; }
    fi
    status=0
    cargo "$@" || status=$?
    MTG_ENGINE_LOCK_FD=9 python3 -B scripts/engine-cache.py prune >/dev/null || :
    exit "$status"
' engine-dev "$action" --locked "$@"
