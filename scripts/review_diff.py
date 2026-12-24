"""Compare this checkout with its merge base on origin/main: mechanic-named variants, KIR variants, SDK names.

`check:engine:gate` runs this after the test build; `npm run check:engine:review-diff`
builds first and runs it alone, for the PR body before review.

- Mechanic-named variants: scans KIR enums, `Reason` and interpreter `*Stage` enums
  in both head and base (`git archive`). Any group whose mechanic-named count rises
  above base fails, naming the new variants.
- KIR variants added and removed: every contracts-crate enum whose variants the
  compiler constructs, read from each tree (report only).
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
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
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

ROOT = Path(__file__).resolve().parents[1]
# Rust build inputs of the schema export: a commit's export is keyed by these trees.
SDK_KEY_PATHS = ('Cargo.toml', 'Cargo.lock', 'packages/game-engine/crates', 'packages/game-server/src',
                 'packages/game-server/Cargo.toml', 'packages/game-server/build.rs')
PRESENTATION = 'packages/game-server/tools/presentation.schema.json'
SDK_CACHE_KEEP = 32
SCAN_PATHS = ('packages/game-engine/crates/contracts/src', 'packages/game-engine/crates/compiler/src',
              'packages/game-engine/crates/view/src', 'packages/game-engine/crates/core/src/engine/kir')
KIR_VARIANT_ENUMS = ('Verb', 'Node', 'StaticEffect', 'StaticRule', 'Atom', 'Destination',
                     'EventPattern', 'Payment', 'Amount', 'SetExpr', 'Ref', 'Cond', 'Until',
                     'InstallableRule', 'ReplacedEvent', 'EventChange', 'ReplacementUses')
EXTRA_MECHANICS = ('Cascade', 'Demonstrate', 'Hideaway', 'Proliferate',
                   'Dash', 'Dashed', 'Encore', 'Unearth', 'Myriad', 'Saga', 'Lore', 'Stun', 'Populate',
                   'Transform', 'Transformed', 'Scry', 'Scried', 'Surveil', 'Surveilled',
                   'Hybrid', 'Mulligan', 'Monarch', 'Initiative', 'Regenerate', 'Regenerated',
                   'Storm', 'Amass', 'LivingWeapon', 'ForMirrodin', 'JobSelect', 'Disturb')
LEXICAL_NOISE = re.compile(
    r'(?P<comment>//[^\n]*|/\*)|(?P<raw>(?:br|cr|r)(?P<hashes>\#*)".*?"(?P=hashes))'
    r'|(?P<string>"(?:\\.|[^"\\])*")|(?P<char>\'(?:\\.|[^\'\\\n])\')', re.S,
)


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


# ---- KIR variants & mechanic-named variant check ----------------------------

def rust_source(text):
    """Mask comments and literals so enum/brace scans skip non-code text."""
    code, cursor = [], 0
    while match := LEXICAL_NOISE.search(text, cursor):
        code.append(text[cursor:match.start()])
        end = match.end()
        if match['comment'] == '/*':
            depth = 1
            while depth:
                marker = re.search(r'/\*|\*/', text[end:])
                if not marker:
                    raise Failure('unterminated Rust block comment')
                depth += 1 if marker[0] == '/*' else -1
                end += marker.end()
        code.append(re.sub(r'[^\n]', ' ', text[match.start():end]))
        cursor = end
    code.append(text[cursor:])
    return ''.join(code)


def body(source, start):
    opening = source.index('{', start)
    depth = 0
    for delimiter in re.finditer(r'[{}]', source[opening:]):
        depth += 1 if delimiter[0] == '{' else -1
        if depth == 0:
            return source[opening + 1:opening + delimiter.start()]
    raise Failure('unterminated Rust body')


def enum_variants(contents):
    start = depth = 0
    for token in re.finditer(r'[][(){},]', contents + ','):
        if token[0] == ',' and depth == 0:
            if match := re.match(r'\s*(?:#\[[^\]]*\]\s*)*(\w+)', contents[start:token.start()]):
                yield match[1]
            start = token.end()
        elif token[0] in '[({':
            depth += 1
        elif token[0] in '])}':
            depth -= 1


def scan_tree(crates):
    """Inventory compiler-constructed KIR variants and mechanic-named enum variants."""
    crates = Path(crates)
    declared = defaultdict(set)
    enums = defaultdict(list)
    compiler_parts = []
    tracked = {'KeywordAbility', 'BuiltinId', 'Reason', *KIR_VARIANT_ENUMS}
    for sub in ('contracts/src', 'compiler/src', 'view/src', 'core/src/engine/kir'):
        root = crates / sub
        if not root.is_dir():
            continue
        for path in sorted(root.rglob('*.rs')):
            name = path.relative_to(crates).as_posix()
            code = rust_source(path.read_text())
            if name.startswith('compiler/src/'):
                compiler_parts.append(code)
                continue
            for match in re.finditer(r'\benum\s+(\w+)', code):
                enum = match[1]
                if name.startswith('contracts/src/'):
                    members = list(enum_variants(body(code, match.end())))
                    declared[enum].update(members)
                    if enum in KIR_VARIANT_ENUMS and not name.startswith('contracts/src/kir/'):
                        continue
                    if enum in tracked:
                        enums[enum].append((name, members))
                elif enum == 'Reason' or (name.startswith('core/src/engine/kir/') and enum.endswith('Stage')):
                    enums[enum].append((name, list(enum_variants(body(code, match.end())))))

    compiler = '\n'.join(compiler_parts)
    constructed = set(re.findall(r'\b(' + '|'.join(declared) + r')::[A-Z]', compiler)) if declared else set()
    kir_variants = {enum: sorted(declared[enum]) for enum in sorted(constructed)}

    def one(name, optional=False):
        matches = enums[name]
        if optional and not matches:
            return []
        if len(matches) != 1:
            raise Failure(f'expected one {name} enum, found {len(matches)}')
        return matches[0][1]

    def words(identifier):
        return ' '.join(re.findall(r'[A-Z][a-z]*|[a-z]+', identifier))

    mechanics = set(one('KeywordAbility') + one('BuiltinId', optional=True)) | set(EXTRA_MECHANICS)
    mechanic_pattern = re.compile(r'\b(?:' + '|'.join(re.escape(words(m)) for m in sorted(mechanics)) + r')\b')
    groups = {enum: one(enum, optional=True) for enum in (*KIR_VARIANT_ENUMS, 'Reason')}
    groups['interpreter stages'] = [f'{name}::{enum}::{variant}'
                                    for enum, decls in enums.items() if enum.endswith('Stage')
                                    for name, members in decls for variant in members]
    mechanic_named = {
        group: sorted(variant for variant in members if mechanic_pattern.search(words(variant.rsplit('::', 1)[-1])))
        for group, members in groups.items()
    }
    return {'kir_variants': kir_variants, 'mechanic_named': mechanic_named}


def compare_mechanic_named(base, head):
    failures = []
    before, after = base['mechanic_named'], head['mechanic_named']
    for group in sorted(before.keys() | after.keys()):
        old, new = before.get(group, []), after.get(group, [])
        if len(new) > len(old):
            added = sorted(set(new) - set(old))
            failures.append('\n'.join([f'mechanic_named_variants.{group}: base {len(old)} -> head {len(new)}',
                                       *(f'    + {name}' for name in added)]))
    return failures


def kir_variant_changes(base, head):
    added, removed = [], []
    for enum in sorted(base['kir_variants'].keys() | head['kir_variants'].keys()):
        old = set(base['kir_variants'].get(enum, ()))
        new = set(head['kir_variants'].get(enum, ()))
        added += [f'{enum}::{name}' for name in sorted(new - old)]
        removed += [f'{enum}::{name}' for name in sorted(old - new)]
    return added, removed


def count_both(base):
    """Scan the base and head trees fresh."""
    with tempfile.TemporaryDirectory(prefix='review-diff-') as scratch:
        tree = Path(scratch)
        archive = subprocess.Popen(['git', '-C', str(ROOT), 'archive', base, *SCAN_PATHS], stdout=subprocess.PIPE)
        subprocess.run(['tar', '-x', '-C', str(tree)], stdin=archive.stdout, check=True)
        if archive.wait():
            raise Failure(f'git archive {base} failed')
        base_counts = scan_tree(tree / 'packages/game-engine/crates')
        head_counts = scan_tree(ROOT / 'packages/game-engine/crates')
    return base_counts, head_counts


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


def build_server():
    """Build only the `host` test target (which builds `mtg-server` with the exact
    workspace feature set of `check:engine:gate`) so review-diff shares 100% of
    the gate cache without compiling the other 14 test binaries."""
    command = ('lock=$(python3 -B scripts/engine-cache.py lock); mkdir -p "$(dirname -- "$lock")"; '
               'exec 9>>"$lock"; flock 9; MTG_ENGINE_LOCK_FD=9 python3 -B scripts/engine-cache.py check >&2; '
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
                              'ensure', '--ref', base, '--profile', 'release'], capture_output=True, text=True)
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
    args = parser.parse_args()
    started = time.monotonic()
    try:
        base = merge_base()
        base_counts, head_counts = count_both(base)
        failures = compare_mechanic_named(base_counts, head_counts)
        lines = [f'review-diff: base {base} (merge base of HEAD and origin/main)']
        lines += ['Mechanic-named variants: ' + (f'{len(failures)} FAILED' if failures else 'none above base')]
        lines += [f'  FAIL {failure}' for failure in failures]
        added, removed = kir_variant_changes(base_counts, head_counts)
        lines += listing('KIR variants added', added) + listing('KIR variants removed', removed)
        head_export = None
        server = None
        if args.identical:
            built = Path(tempfile.mkdtemp(prefix='review-identical-build-'))
            server = rework_baseline().build(ROOT, built, 'release', server=True)[1]
        elif args.cached:
            head_export = worktree_tracked_export()
        else:
            if args.build:
                build_server()
            server = Path(os.environ.get('CARGO_TARGET_DIR', ROOT / 'target')) / 'debug/mtg-server'
            if not server.is_file():
                raise Failure(f'{server} is missing; rerun with --build')
        sdk = sdk_changes(base, server, head_export=head_export, persist=not args.cached)
        if isinstance(sdk, str):
            lines.append(f'SDK names: {sdk}')
        else:
            lines += listing('SDK names added', sdk[0]) + listing('SDK names removed', sdk[1])
        if args.identical:
            # A refactor changes no KIR variant, SDK name, compiler output, pod or wire pin.
            failures += [f'KIR variant {name} added or removed' for name in added + removed]
            failures += ([sdk] if isinstance(sdk, str) else [f'SDK name {name} changed' for name in sdk[0] + sdk[1]])
            identical_lines, identical_failures = identical(base, built, server)
            shutil.rmtree(built)
            lines += identical_lines + [f'  FAIL {failure}' for failure in identical_failures]
            failures += identical_failures
            lines.append(f'Zero diff: {"FAILED" if failures else "identical"} ({time.monotonic() - started:.0f} s)')
    except Failure as error:
        print(f'review-diff: FAILED: {error}', file=sys.stderr)
        return 1
    print('\n'.join(lines))
    return 1 if failures else 0


if __name__ == '__main__':
    sys.exit(main())
