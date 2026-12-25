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

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd -P)

need_core=no
need_view=no
need_compiler=no
need_sim=no
has_exclude=no
has_workspace=no
packages=0
tests=0
unique_tests=0
other_target=no
has_features=no
previous=

mark_package_features() {
    case $1 in
        mtg-de|mtg-build-id|mtg-oracle-ast|mtg-contracts) ;;
        mtg-view|mtg-observe) need_view=yes ;;
        mtg-compiler|mtg-catalog) need_compiler=yes ;;
        mtg-core|mtg-core-tests) need_core=yes ;;
        mtg-witness) need_core=yes; need_compiler=yes ;;
        mtg-sim) need_core=yes; need_compiler=yes; need_sim=yes ;;
        mtg-env|mtg-server) need_core=yes; need_sim=yes ;;
        *) need_core=yes ;;
    esac
}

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
            has_workspace=yes
            need_core=yes
            need_compiler=yes
            need_sim=yes
            ;;
        --lib|--bins|--bin|--bin=*|--examples|--example|--example=*|--benches|--bench|--bench=*|--all-targets|--tests|--doc) other_target=yes ;;
    esac
    if [ -n "$package" ]; then
        packages=$((packages + 1))
        mark_package_features "$package"
    fi
    if [ -n "$test_name" ]; then
        tests=$((tests + 1))
        case $test_name in
            cards|rules|recovery|host|printed_decoder|declare) unique_tests=$((unique_tests + 1)) ;;
        esac
    fi
    previous=$arg
done

# Bare `engine:dev -- check` (no `-p`, `--workspace`, or `--exclude`) checks
# only crates with changed files plus their direct dependents. Pass `--workspace`
# explicitly to check the whole workspace.
if [ "$action" = check ] && [ "$packages" -eq 0 ]; then
    if [ "$has_workspace" = yes ] || [ "$has_exclude" = yes ]; then
        echo "engine-dev: check scope: whole workspace (--workspace)" >&2
    else
        scope_line=$(python3 -B - "$root" <<'PY'
import pathlib, subprocess, sys, tomllib

root = pathlib.Path(sys.argv[1])
manifest = root / "Cargo.toml"
if not manifest.is_file():
    print("workspace\tmissing Cargo.toml")
    sys.exit(0)
data = tomllib.loads(manifest.read_text(encoding="utf-8"))
members = data.get("workspace", {}).get("members", [])
member_pkgs = []
direct_deps = {}
for rel in members:
    mp = root / rel / "Cargo.toml"
    if not mp.is_file():
        continue
    pkg = tomllib.loads(mp.read_text(encoding="utf-8"))
    name = pkg.get("package", {}).get("name")
    if not name:
        continue
    member_pkgs.append((rel.rstrip("/") + "/", name))
    deps = set()
    for sec in ("dependencies", "dev-dependencies", "build-dependencies"):
        for dep in pkg.get(sec, {}):
            deps.add(dep)
    direct_deps[name] = deps
known = set(direct_deps)
member_pkgs.sort(key=lambda item: len(item[0]), reverse=True)
dependents = {name: set() for name in known}
for crate, deps in direct_deps.items():
    for dep in deps:
        if dep in known:
            dependents[dep].add(crate)

def git(*args):
    r = subprocess.run(["git", "--no-optional-locks", *args], cwd=root, capture_output=True, text=True)
    return r.stdout if r.returncode == 0 else None

def classify(paths):
    changed = set()
    tests_changed = False
    for p in paths:
        if not p:
            continue
        if (
            p in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "clippy.toml", ".clippy.toml", "packages/game-engine/crates/build_identity.rs")
            or p.startswith((".cargo/", "packages/game-engine/tests/fixtures/"))
        ):
            return "workspace", f"shared input changed ({p})", False
        if p.startswith("packages/game-engine/crates/core/tests/"):
            if "mtg-core-tests" in known:
                changed.add("mtg-core-tests")
                tests_changed = True
            continue
        if p.startswith("packages/game-server/sdk/"):
            if p.startswith("packages/game-server/sdk/schema/") and "mtg-server" in known:
                changed.add("mtg-server")
                tests_changed = True
            continue
        for prefix, name in member_pkgs:
            if p.startswith(prefix):
                changed.add(name)
                rel_in_pkg = p[len(prefix):]
                if (
                    name == "mtg-core-tests"
                    or rel_in_pkg.startswith("tests/")
                    or "/tests/" in f"/{rel_in_pkg}"
                    or rel_in_pkg.endswith(("/tests.rs", "_tests.rs", "_test.rs"))
                    or rel_in_pkg in ("tests.rs", "test.rs")
                ):
                    tests_changed = True
                break
    return "crates", sorted(changed), tests_changed

status = git("status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=all")
if status is None:
    print("workspace\tgit unavailable")
    sys.exit(0)
paths = [entry[3:] for entry in status.split("\0") if len(entry) > 3]
base = git("merge-base", "HEAD", "refs/remotes/origin/main")
if base:
    committed = git("diff", "--name-only", "--no-renames", "-z", base.strip(), "HEAD")
    if committed is None:
        print("workspace\tgit diff unavailable")
        sys.exit(0)
    paths.extend(p for p in committed.split("\0") if p)
kind, detail, tests_changed = classify(sorted(set(paths)))
if kind == "workspace":
    print(f"workspace\t{detail}")
    sys.exit(0)
if not detail:
    print("workspace\tno changed crates")
    sys.exit(0)
scope = set(detail)
for c in detail:
    scope.update(dependents.get(c, ()))
print("crates\t" + ",".join(detail) + "\t" + " ".join(sorted(scope)) + "\t" + ("yes" if tests_changed else "no"))
PY
        )
        scope_kind=$(printf '%s\n' "$scope_line" | cut -f1)
        if [ "$scope_kind" = crates ]; then
            scope_changed=$(printf '%s\n' "$scope_line" | cut -f2)
            scope_crates=$(printf '%s\n' "$scope_line" | cut -f3)
            scope_tests=$(printf '%s\n' "$scope_line" | cut -f4)
            scope_extra=
            if [ "$scope_tests" = yes ] && [ "$other_target" = no ]; then
                scope_extra=" --tests"
                set -- --tests "$@"
            fi
            echo "engine-dev: check scope: changed crates ($scope_changed) + direct dependents ($scope_crates)$scope_extra; pass --workspace for whole workspace" >&2
            rev_crates=
            for crate in $scope_crates; do
                rev_crates="$crate${rev_crates:+ $rev_crates}"
            done
            for crate in $rev_crates; do
                packages=$((packages + 1))
                mark_package_features "$crate"
                set -- -p "$crate" "$@"
            done
        else
            scope_reason=$(printf '%s\n' "$scope_line" | cut -f2)
            echo "engine-dev: check scope: whole workspace ($scope_reason)" >&2
            has_workspace=yes
            set -- --workspace "$@"
        fi
    fi
fi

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
