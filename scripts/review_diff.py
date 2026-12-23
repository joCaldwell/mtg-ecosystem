"""Compare this checkout with its merge base on origin/main: guardrails, KIR variants, SDK names.

`check:engine:gate` runs this after the test build; `npm run check:engine:review-diff`
builds first and runs it alone, for the PR body before review.

- Guardrails: HEAD's `rework_sweep_guardrails.guardrails()` counts the head tree and
  the base tree (`git archive` of the engine crates and fixtures), both fresh on
  every run. Any row above base fails, naming the row, both counts and the head
  sites missing from base. `single_producer_kir_variants` leaves out the variants
  in `accepted-single-producer-variants.json`, each named with the queue item that
  accepted it. An entry fails when its variant is declared at head but is not
  single-producer there, or was declared at base and is gone; an entry declared in
  neither tree is pending and is printed.
- KIR variants added and removed, from the counter's `kir_variants`: every contracts-crate
  enum whose variants the compiler constructs, read from each tree.
- SDK names added and removed (report only), from the Rust schema export: head from
  the built `mtg-server`, base from a cache keyed by the Rust source trees. A run on
  a clean tree writes its own export; `rework-baseline.py ensure` writes the base's.

- `--identical` (refactor PRs): also builds release binaries and fails on any KIR
  variant, SDK name or tracked wire pin change, on any whole-archive compiler output
  byte (coverage, bulk IR, tier scan; only `producer_build_id` may differ) against
  `rework-baseline.py ensure`'s base, on any change to the schema export, and on any
  `PODS` row or proof digest (final state, accepted-input journal) change.

Usage: sh scripts/engine-env.sh python3 -B scripts/review_diff.py --build|--built|--identical
"""
import argparse
from concurrent.futures import ProcessPoolExecutor, ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
import blocker_labels
from inputs import current_archive
import quiet_output
from rework_sweep_guardrails import SINGLE_PRODUCER_ENUMS, binder_guardrails, guardrails

ROOT = Path(__file__).resolve().parents[1]
ACCEPTED = Path(__file__).with_name('accepted-single-producer-variants.json')
SINGLE = 'single_producer_kir_variants'
GROUPED = 'mechanic_named_variants'
# Rust build inputs of the schema export: a commit's export is keyed by these trees.
SDK_KEY_PATHS = ('Cargo.toml', 'Cargo.lock', 'packages/game-engine/crates', 'packages/game-server/src',
                 'packages/game-server/Cargo.toml', 'packages/game-server/build.rs')
PRESENTATION = 'packages/game-server/tools/presentation.schema.json'
SDK_CACHE_KEEP = 32


class Failure(Exception):
    pass


def git(*args, cwd=ROOT, check=True):
    result = subprocess.run(['git', '-C', str(cwd), *args], capture_output=True, text=True)
    if check and result.returncode:
        raise Failure(f'git {" ".join(args)}: {result.stderr.strip()}')
    return result.stdout.strip() if result.returncode == 0 else None


def merge_base(cwd=ROOT):
    if git('rev-parse', '--verify', '--quiet', 'refs/remotes/origin/main^{commit}', cwd=cwd, check=False) is None:
        raise Failure('origin/main is missing; run `git fetch origin main` and rerun')
    base = git('merge-base', 'HEAD', 'origin/main', cwd=cwd, check=False)
    if not base:
        raise Failure('HEAD has no merge base with origin/main; run `git fetch origin main`, merge it and rerun')
    return base


# ---- guardrails -------------------------------------------------------------

def rows(counts):
    """Each count row: top-level rows and one row per mechanic-named group."""
    out = {}
    for name, value in counts.items():
        if name in ('source_sha256', 'kir_variants'):
            continue
        if name == GROUPED:
            out.update({f'{GROUPED}.{group}': data for group, data in value.items()})
        elif isinstance(value, dict) and isinstance(value.get('count'), int):
            out[name] = value
        else:
            raise Failure(f'guardrail row {name} has no integer count')
    return out


def entries(row):
    """The row's named sites, as strings."""
    found = set()
    for key, value in row.items():
        if key in ('count', 'all_variants', 'quantity_modifications'):
            continue
        if isinstance(value, dict):
            found.update(f'{name}: {site}' for name, site in value.items())
        elif isinstance(value, list):
            found.update(item if isinstance(item, str) else json.dumps(item, sort_keys=True) for item in value)
    return found


def declared(counts, variant):
    enum, _, name = variant.partition('::')
    return name in enum_variants(counts, enum)


def enum_variants(counts, enum):
    if enum == 'QuantityModification':
        return counts[SINGLE].get('quantity_modifications', ())
    return counts[GROUPED].get(enum, {}).get('all_variants', ())


def load_accepted(path=ACCEPTED):
    try:
        listed = json.loads(path.read_text())
    except (OSError, json.JSONDecodeError) as error:
        raise Failure(f'{path.name}: {error}') from None
    shape = re.compile(r'(' + '|'.join(SINGLE_PRODUCER_ENUMS) + r')::[A-Z]\w*')
    seen = {}
    for entry in listed if isinstance(listed, list) else [listed]:
        if (not isinstance(entry, dict) or set(entry) != {'variant', 'item'}
                or not isinstance(entry['variant'], str) or not shape.fullmatch(entry['variant'])
                or not isinstance(entry['item'], str) or not re.fullmatch(r'[A-Z]+-\d+', entry['item'])
                or entry['variant'] in seen):
            raise Failure(f'{path.name}: malformed or duplicate entry {json.dumps(entry)}; '
                          'each entry is {"variant": "<KIR enum>::<Variant>", "item": "<QUEUE-ID>"}')
        seen[entry['variant']] = entry['item']
    return seen


def check_accepted(accepted, base, head):
    """Failures and printed lines for the accepted single-producer list."""
    failures, lines = [], []
    head_single = set(head[SINGLE]['sites'])
    for variant, item in sorted(accepted.items()):
        if declared(head, variant):
            if variant in head_single:
                lines.append(f'  {variant} ({item}): single-producer at {head[SINGLE]["sites"][variant]}')
            else:
                failures.append(f'accepted {variant} ({item}) is no longer single-producer at head; '
                                f'remove its entry from {ACCEPTED.name}')
        elif declared(base, variant):
            failures.append(f'accepted {variant} ({item}) was removed at head; remove its entry from {ACCEPTED.name}')
        else:
            lines.append(f'  {variant} ({item}): pending, not declared yet')
    return failures, lines


def compare_guardrails(base, head, accepted):
    """Failures (one per risen row, with its new sites) and the number of rows compared."""
    before, after = rows(base), rows(head)
    if set(before) != set(after):
        raise Failure(f'guardrail rows differ between trees: {sorted(set(before) ^ set(after))}')
    failures = []
    for name in sorted(after):
        old, new = before[name]['count'], after[name]['count']
        added = entries(after[name]) - entries(before[name])
        if name == SINGLE:
            old -= len(set(before[name]['sites']) & set(accepted))
            new -= len(set(after[name]['sites']) & set(accepted))
            added = {site for site in added if site.split(': ', 1)[0] not in accepted}
        if new > old:
            failures.append('\n'.join([f'{name}: base {old} -> head {new}',
                                       *(f'    + {site}' for site in sorted(added))]))
    return failures, len(after)


def kir_variant_changes(base, head):
    added, removed = [], []
    for enum in sorted(base['kir_variants'].keys() | head['kir_variants'].keys()):
        old = set(base['kir_variants'].get(enum, ()))
        new = set(head['kir_variants'].get(enum, ()))
        added += [f'{enum}::{name}' for name in sorted(new - old)]
        removed += [f'{enum}::{name}' for name in sorted(old - new)]
    return added, removed


def count_tree(crates):
    return guardrails(Path(crates))


def count_both(base):
    """Count the base and head trees in parallel; both are counted fresh."""
    with tempfile.TemporaryDirectory(prefix='review-diff-') as scratch:
        tree = Path(scratch)
        # The counter also reads the crates' sibling fixtures and the repo's scripts.
        paths = ['packages/game-engine/crates', 'packages/game-engine/tests/fixtures', 'scripts']
        archive = subprocess.Popen(['git', '-C', str(ROOT), 'archive', base, *paths], stdout=subprocess.PIPE)
        subprocess.run(['tar', '-x', '-C', str(tree)], stdin=archive.stdout, check=True)
        if archive.wait():
            raise Failure(f'git archive {base} failed')
        head_cut = current_archive()
        base_cut = current_archive(tree / 'packages/game-engine/tests/fixtures')
        with ProcessPoolExecutor(max_workers=4) as pool:
            head_rows = pool.submit(count_tree, ROOT / 'packages/game-engine/crates')
            base_rows = pool.submit(count_tree, tree / 'packages/game-engine/crates')
            binders = {cut: pool.submit(binder_guardrails, cut) for cut in {head_cut, base_cut}}
            head = {**head_rows.result(), **binders[head_cut].result()}
            base_counts = {**base_rows.result(), **binders[base_cut].result()}
    return base_counts, head


# ---- SDK names --------------------------------------------------------------

def schema_names(node, path, out):
    if isinstance(node, list):
        for item in node:
            schema_names(item, path, out)
        return
    if not isinstance(node, dict):
        return
    for name, child in (node.get('properties') or {}).items():
        out.add(f'{path}.{name}')
        schema_names(child, f'{path}.{name}', out)
    values = ([node['const']] if 'const' in node else []) + list(node.get('enum') or ())
    out.update(f'{path}={value}' for value in values if isinstance(value, str))
    for key in ('oneOf', 'anyOf', 'allOf', 'items', 'additionalProperties'):
        schema_names(node.get(key), path, out)


def sdk_names(export, presentation):
    """`Type`, `Type.field[.field]` and `Type.field=tag`; a root's own body is `root:<name>`.
    Definitions are Rust type names, shared across roots, so they carry no root."""
    names = set()
    protocol = export['schema']
    if isinstance(protocol.get('$defs'), dict) and isinstance(protocol.get('roots'), dict):
        defs = protocol['$defs']
        for root, ref in sorted(protocol['roots'].items()):
            names.add(f'root:{root}')
            target = ref.get('$ref', '') if isinstance(ref, dict) else ''
            if target.startswith('#/$defs/'):
                schema_names(defs.get(target[len('#/$defs/'):]), f'root:{root}', names)
        for name, definition in defs.items():
            names.add(name)
            schema_names(definition, name, names)
        standalone_roots = {'bootstrap': export['bootstrap'], 'presentation': presentation}
    else:
        standalone_roots = {name: value for name, value in protocol.items() if isinstance(value, dict)}
        standalone_roots.update(bootstrap=export['bootstrap'], presentation=presentation)
    for root, schema in sorted(standalone_roots.items()):
        names.add(f'root:{root}')
        schema_names({key: value for key, value in schema.items() if key != 'definitions'}, f'root:{root}', names)
        for name, definition in (schema.get('definitions') or {}).items():
            names.add(name)
            schema_names(definition, name, names)
    return names


def sdk_key(commit, cwd=ROOT):
    trees = [f'{path}={git("rev-parse", f"{commit}:{path}", cwd=cwd, check=False) or "missing"}'
             for path in SDK_KEY_PATHS]
    return hashlib.sha256('\n'.join(trees).encode()).hexdigest()[:24]


def sdk_cache(cwd=ROOT):
    common = Path(git('rev-parse', '--path-format=absolute', '--git-common-dir', cwd=cwd))
    return common.parent / 'generated/sdk-schema-exports'


def export_schema(server):
    export = {}
    for name, operation in (('schema', 'schema'), ('bootstrap', 'bootstrap-schema')):
        result = subprocess.run([str(server), operation], capture_output=True, text=True)
        if result.returncode:
            raise Failure(f'{server} {operation} failed: {result.stderr.strip()[-400:]}')
        export[name] = json.loads(result.stdout)
    return export


def store_export(key, export, cwd=ROOT):
    cache = sdk_cache(cwd)
    cache.mkdir(parents=True, exist_ok=True)
    target = cache / f'{key}.json'
    if not target.exists():
        handle, partial = tempfile.mkstemp(dir=cache, prefix=f'{key}.partial-')
        with os.fdopen(handle, 'w') as stream:
            json.dump(export, stream, sort_keys=True)
        os.replace(partial, target)
    for old in sorted(cache.glob('*.json'), key=lambda path: path.stat().st_mtime, reverse=True)[SDK_CACHE_KEEP:]:
        old.unlink(missing_ok=True)


def cached_sdk_export(commit):
    return (sdk_cache() / f'{sdk_key(commit)}.json').is_file()


def cached_export(base_key, head_key, head_export, cache):
    """The base's export: the head's own when the Rust trees match, else the cache's, else None."""
    if base_key == head_key:
        return head_export
    cached = cache / f'{base_key}.json'
    if not cached.is_file():
        return None
    os.utime(cached)  # pruning keeps the most recently used exports
    return json.loads(cached.read_text())


def tracked_export(commit, cwd=ROOT):
    """Fallback base export from the commit's tracked schema snapshots (verified on main by host::sdk_schema_export)."""
    protocol = git('show', f'{commit}:packages/game-server/sdk/schema/protocol.schema.json', cwd=cwd, check=False)
    bootstrap = git('show', f'{commit}:packages/game-server/sdk/schema/bootstrap.schema.json', cwd=cwd, check=False)
    if not protocol or not bootstrap:
        return None
    try:
        return {'schema': json.loads(protocol), 'bootstrap': json.loads(bootstrap)}
    except json.JSONDecodeError:
        return None


def worktree_tracked_export(cwd=ROOT):
    """Read the worktree's schema snapshots directly (only valid after host::sdk_schema_export passed on this exact Rust tree)."""
    try:
        protocol = (cwd / 'packages/game-server/sdk/schema/protocol.schema.json').read_text()
        bootstrap = (cwd / 'packages/game-server/sdk/schema/bootstrap.schema.json').read_text()
        return {'schema': json.loads(protocol), 'bootstrap': json.loads(bootstrap)}
    except (OSError, json.JSONDecodeError) as error:
        raise Failure(f'cannot read tracked schema snapshots: {error}') from None


def sdk_changes(base, server, head_export=None, persist=True):
    """(added, removed) or a notice string when the base export is unavailable."""
    if head_export is None:
        head_export = export_schema(server)
    head = sdk_names(head_export, json.loads((ROOT / PRESENTATION).read_text()))
    head_key = sdk_key('HEAD')
    clean = not git('status', '--porcelain', '--untracked-files=all', '--', *SDK_KEY_PATHS)
    if clean and persist:
        store_export(head_key, head_export)
    base_export = cached_export(sdk_key(base), head_key if clean else None, head_export, sdk_cache())
    if base_export is None:
        base_export = tracked_export(base)
    if base_export is None:
        return (f'no cached schema export for base {base[:12]}; to list SDK names, run '
                f'`sh scripts/engine-env.sh python3 -B scripts/rework-baseline.py ensure --ref {base}` and rerun')
    presentation = git('show', f'{base}:{PRESENTATION}', check=False)
    names = sdk_names(base_export, json.loads(presentation) if presentation else {})
    return sorted(head - names), sorted(names - head)


def build_server(verbose=False):
    """Build only the `host` test target (which builds `mtg-server` with the exact
    workspace feature set of `check:engine:gate`) so review-diff shares 100% of
    the gate cache without compiling the other 14 test binaries."""
    admit = ('MTG_ENGINE_LOCK_FD=9 python3 -B scripts/engine-cache.py check >&2; '
             if verbose else
             'out=$(MTG_ENGINE_LOCK_FD=9 python3 -B scripts/engine-cache.py check 2>&1) || { printf "%s\\n" "$out" >&2; exit 1; }; ')
    command = ('lock=$(python3 -B scripts/engine-cache.py lock); mkdir -p "$(dirname -- "$lock")"; '
               f'exec 9>>"$lock"; flock 9; {admit}'
               'cargo test --locked --workspace --features mtg-core/testkit --test host --no-run --quiet >&2')
    if subprocess.run(['sh', '-ec', command], cwd=ROOT).returncode:
        raise Failure('mtg-server build failed')


# ---- zero diff (--identical) ------------------------------------------------

# Seeded pods from the tracked commander-foundations profile: each run of two
# unrotated games proves both, so every pod's final state and journal digests
# (the full accepted-input sequence) are compared, with its row.
PODS = [['commander-foundations-v1', '--games', '2', '--threads', '2', '--seed-start', seed] for seed in ('0', '17')]
# Tracked wire pins: SDK schemas and digests, presentation schema, save fixtures.
WIRE_PINS = ('packages/game-server/sdk/schema', 'packages/game/sdk-qualification.json', PRESENTATION,
             'packages/game-engine/tests/fixtures/saves', 'packages/game-engine/tests/fixtures/proved-account-digests.json')


def rework_baseline():
    from importlib import util
    spec = util.spec_from_file_location('rework_baseline', Path(__file__).with_name('rework-baseline.py'))
    module = util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def run_to(command, stdout):
    with open(stdout, 'wb') as handle:
        result = subprocess.run([str(part) for part in command], stdout=handle, stderr=subprocess.PIPE)
    if result.returncode:
        raise Failure(f'{" ".join(map(str, command[:3]))} failed: {result.stderr.decode()[-400:]}')


def compile_outputs(sim, tier_scan, archive, out):
    """HEAD's whole-archive coverage, bulk IR and tier scan, as `rework-baseline.py ensure` writes the base's."""
    with ThreadPoolExecutor(max_workers=2) as pool:
        jobs = [pool.submit(run_to, [sim, 'catalog', 'coverage', archive, '--out', out / 'coverage'], out / 'coverage.json'),
                pool.submit(run_to, [sim, 'catalog', 'build-ir', archive, '--out', out / 'bulk'], out / 'bulk-build.json')]
        for job in jobs:
            job.result()
    blocker_labels.label_coverage(out / 'coverage')
    run_to([tier_scan, out / 'bulk/catalog.json'], out / 'tiers.json')


def pod_digests(sim, out):
    """Per pod: the row (outcome, turns, decisions, rule steps...) and the proof's state and journal digests."""
    games = []
    for index, pod in enumerate(PODS):
        run_to([sim, 'bench-pods', *pod], out / f'pods-{index}.json')
        report = json.loads((out / f'pods-{index}.json').read_text())
        games += [{'pod': ' '.join(pod), **row} for row in report['rows']]
        games += [{'pod': ' '.join(pod), 'proof': proof} for proof in report['proofs']]
    return games


def strip_build_id(node):
    """Drop `producer_build_id` and `manifest_sha256` (bulk-build.json's digest of the manifest, which holds it)."""
    if isinstance(node, dict):
        return {key: strip_build_id(value) for key, value in node.items()
                if key not in ('producer_build_id', 'manifest_sha256')}
    return [strip_build_id(item) for item in node] if isinstance(node, list) else node


def describe(old, new, path=''):
    """The first differing path; records in lists are named by oracle_id when they have one."""
    if isinstance(old, dict) and isinstance(new, dict):
        for key in sorted(old.keys() | new.keys()):
            if old.get(key, '<missing>') != new.get(key, '<missing>'):
                return describe(old.get(key, '<missing>'), new.get(key, '<missing>'), f'{path}.{key}')
    elif isinstance(old, list) and isinstance(new, list):
        if len(old) != len(new):
            return f'{path or "/"}: {len(old)} -> {len(new)} entries'
        for index, (a, b) in enumerate(zip(old, new)):
            if a != b:
                named = (a.get('oracle_id') or a.get('pod')) if isinstance(a, dict) else (a[0] if isinstance(a, list) and a else None)
                label = f'{index}' + (f' {named}' if isinstance(named, str) else '')
                differing = sum(x != y for x, y in zip(old, new))
                return describe(a, b, f'{path}[{label}]') + (f' (+{differing - 1} more entries)' if differing > 1 else '')
    return f'{path or "/"}: {json.dumps(old)[:160]} -> {json.dumps(new)[:160]}'


def compiler_files(directory):
    """Whole-archive compiler outputs: coverage, the bulk files (catalog, index, provenance, manifest), tiers."""
    return {str(path.relative_to(directory)) for path in directory.rglob('*') if path.is_file()
            and path.relative_to(directory).parts[0] in ('bulk', 'coverage', 'coverage.json', 'bulk-build.json', 'tiers.json')}


def compare_file(base, head, relative):
    old, new = base / relative, head / relative
    if not new.is_file():
        return f'{relative}: missing at head'
    if not old.is_file():
        return f'{relative}: missing at base'
    if old.read_bytes() == new.read_bytes():
        return None
    if relative.endswith('.tsv'):
        lines = set(old.read_text().splitlines()) ^ set(new.read_text().splitlines())
        return f'{relative}: {len(lines)} differing lines, e.g. ' + '; '.join(sorted(lines)[:4])
    a, b = (json.loads(path.read_text()) for path in (old, new))
    if 'producer_build_id' in old.read_text()[:4096]:
        a, b = strip_build_id(a), strip_build_id(b)
        if a == b:
            return None
    return f'{relative}: {describe(a, b)}'


def identical(base, built, server):
    """Gates 1-3 of the zero-diff check; returns (lines, failures)."""
    ensured = subprocess.run([sys.executable, '-B', str(Path(__file__).with_name('rework-baseline.py')),
                              'ensure', '--ref', base], capture_output=True, text=True)
    if ensured.returncode:
        raise Failure(f'rework-baseline.py ensure --ref {base} failed: {ensured.stderr.strip()[-400:]}')
    baseline = json.loads(ensured.stdout)
    base_dir, sim, tier_scan = Path(baseline['directory']), built / 'mtg-sim', built / 'tier-scan'
    failures, archive = [], current_archive()
    with tempfile.TemporaryDirectory(prefix='review-identical-') as scratch, ThreadPoolExecutor(max_workers=3) as pool:
        head_out, base_pods = Path(scratch) / 'head', Path(scratch) / 'base'
        head_out.mkdir()
        base_pods.mkdir()
        compiled = pool.submit(compile_outputs, sim, tier_scan, archive, head_out)
        pods = [pool.submit(pod_digests, binary, out) for binary, out in ((base_dir / 'mtg-sim', base_pods), (sim, head_out))]
        compiled.result()
        files = sorted(compiler_files(base_dir) | compiler_files(head_out))
        failures += [f'compiler {diff}' for diff in (compare_file(base_dir, head_out, name) for name in files) if diff]
        old, new = (job.result() for job in pods)
        if old != new:
            failures.append(f'pods {describe(old, new)}')
    lines = [f'Compiler output ({len(files)} files vs {base_dir.name}): ' + ('identical' if not any(
        f.startswith('compiler') for f in failures) else 'DIFFERS'),
             f'Pods ({len(old)} rows and proofs, {len(PODS)} runs): ' + ('identical' if old == new else 'DIFFER')]
    export = export_schema(server)
    cached = cached_export(sdk_key(base), None, export, sdk_cache())
    if cached != export:
        failures.append('wire schema export ' + (describe(cached, export) if cached else 'has no cached base export'))
    pins = git('diff', '--stat', base, '--', *WIRE_PINS)
    if pins:
        failures.append(f'wire pins changed:\n{pins}')
    lines.append('Wire: schema export ' + ('identical' if cached == export else 'DIFFERS')
                 + ', pins ' + ('unchanged' if not pins else 'CHANGED'))
    return lines, failures


def listing(title, names):
    return [f'{title}: {len(names)}', *(f'  {name}' for name in names)] if names else [f'{title}: none']


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    # The head export is cached under HEAD's key, so the binary must be this tree's build.
    fresh = parser.add_mutually_exclusive_group(required=True)
    fresh.add_argument('--build', action='store_true', help='run the gate\'s test build first (standalone use)')
    fresh.add_argument('--built', action='store_true', help='the gate\'s test build has just run')
    fresh.add_argument('--cached', action='store_true',
                       help='the gate reused a verified Rust cache pass (compare tracked schema snapshots without reading target/engine)')
    fresh.add_argument('--identical', action='store_true',
                       help='release build, then fail on any compiler output, pod or wire difference from base')
    parser.add_argument('--verbose', action='store_true',
                        help='print every accepted single-producer variant and empty diff section')
    args = parser.parse_args()
    verbose = args.verbose or quiet_output.is_verbose()
    started = time.monotonic()
    try:
        base = merge_base()
        accepted = load_accepted()
        base_counts, head_counts = count_both(base)
        failures, compared = compare_guardrails(base_counts, head_counts, accepted)
        entry_failures, entry_lines = check_accepted(accepted, base_counts, head_counts)
        failures += entry_failures
        # A count can hold while one variant gains a second producer and another loses one.
        fresh = sorted(set(head_counts[SINGLE]['sites']) - set(base_counts[SINGLE]['sites']) - set(accepted))
        added, removed = kir_variant_changes(base_counts, head_counts)
        head_export = None
        server = None
        if args.identical:
            built = Path(tempfile.mkdtemp(prefix='review-identical-build-'))
            server = rework_baseline().build(ROOT, built, 'release', server=True)[1]
        elif args.cached:
            head_export = worktree_tracked_export()
        else:
            if args.build:
                build_server(verbose=verbose)
            server = Path(os.environ.get('CARGO_TARGET_DIR', ROOT / 'target')) / 'debug/mtg-server'
            if not server.is_file():
                raise Failure(f'{server} is missing; rerun with --build')
        sdk = sdk_changes(base, server, head_export=head_export, persist=not args.cached)
        identical_lines, identical_failures = [], []
        if args.identical:
            # A refactor changes no KIR variant, SDK name, compiler output, pod or wire pin.
            failures += [f'KIR variant {name} added or removed' for name in added + removed]
            failures += ([sdk] if isinstance(sdk, str) else [f'SDK name {name} changed' for name in sdk[0] + sdk[1]])
            identical_lines, identical_failures = identical(base, built, server)
            shutil.rmtree(built)
            failures += identical_failures

        if verbose:
            lines = [f'review-diff: base {base} (merge base of HEAD and origin/main)',
                     f'Guardrails: {compared} rows; ' + (f'{len(failures)} FAILED' if failures else 'none above base'),
                     *[f'  FAIL {f}' for f in failures]]
            if accepted:
                lines += [f'Accepted single-producer variants ({ACCEPTED.name}):', *entry_lines]
            lines += listing('Single-producer KIR variants new at head', fresh)
            lines += listing('KIR variants added', added) + listing('KIR variants removed', removed)
            lines += [f'SDK names: {sdk}'] if isinstance(sdk, str) else listing('SDK names added', sdk[0]) + listing('SDK names removed', sdk[1])
            if args.identical:
                lines += identical_lines + [f'Zero diff: {"FAILED" if failures else "identical"} ({time.monotonic() - started:.0f} s)']
            print('\n'.join(lines))
            return 1 if failures else 0

        pending_entries = [ln for ln in entry_lines if ': pending,' in ln]
        sdk_changed = isinstance(sdk, str) or bool(sdk[0] or sdk[1])
        if not failures and not (fresh or added or removed or sdk_changed or pending_entries or args.identical):
            print(f'review-diff: ok (base {base[:7]}, {compared} guardrails, {len(accepted)} accepted, no KIR/SDK changes)')
            return 0
        lines = [f'review-diff: {"FAILED" if failures else "ok"} (base {base[:7]}, {compared} guardrails, {len(accepted)} accepted)']
        if failures:
            lines.append(quiet_output.format_error_list('review-diff', [f'  FAIL {f}' for f in failures]))
        if pending_entries:
            lines += ['Accepted single-producer variants (pending):', *pending_entries]
        for title, items in [('Single-producer KIR variants new at head', fresh), ('KIR variants added', added), ('KIR variants removed', removed)]:
            if items:
                lines += listing(title, items)
        if isinstance(sdk, str):
            lines.append(f'SDK names: {sdk}')
        else:
            for title, items in [('SDK names added', sdk[0]), ('SDK names removed', sdk[1])]:
                if items:
                    lines += listing(title, items)
        if args.identical:
            lines += identical_lines + [f'Zero diff: {"FAILED" if failures else "identical"} ({time.monotonic() - started:.0f} s)']
        print('\n'.join(lines), file=sys.stderr if failures else sys.stdout)
        return 1 if failures else 0
    except Failure as error:
        print(f'review-diff: FAILED: {error}', file=sys.stderr)
        return 1


if __name__ == '__main__':
    sys.exit(main())
