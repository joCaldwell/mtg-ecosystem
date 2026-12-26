#!/usr/bin/env python3
"""Shared main card-comparison cache, all-card diff against base, and new-card pod builder.

Subcommands:
  ensure-base [--ref REF] [--archive PATH] [--keep N]
      Ensure a compact `{oracle_id: [name, def_sha256]}` index exists for REF
      in the shared cache keyed by compiler-input tree hash + archive sha256.
      Reuses any matching sweep-baselines bulk catalog before building.
  compare --base REF --sim BIN --out DIR [--force] [--archive PATH] [--keep-bulk]
      Compare HEAD's compiled cards against REF's cached index. Skips when
      compiler inputs match REF unless --force is set. Writes gained.txt,
      lost.txt, changed.txt, and compare.json into DIR.
  make-new-card-pods --bulk DIR --compare FILE --out-dir DIR [--pods N] [--seed N]
      Build deterministic 4-deck Commander pods weighted toward newly gained
      cards from compare.json, using only bulk/catalog.json and bulk/index.json.
"""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import random
import shutil
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from inputs import current_archive, store as input_store  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]
COMPILER_KEY_PATHS = (
    'Cargo.toml',
    'Cargo.lock',
    'packages/game-engine/crates/de',
    'packages/game-engine/crates/contracts',
    'packages/game-engine/crates/oracle-ast',
    'packages/game-engine/crates/compiler',
    'packages/game-engine/crates/catalog',
    'packages/game-engine/crates/build-id',
    'packages/game-engine/tests/fixtures/accepted-archives.json',
)
BASIC_BY_COLOR = {'W': 'Plains', 'U': 'Island', 'B': 'Swamp', 'R': 'Mountain', 'G': 'Forest'}


class CompareError(Exception):
    pass


def git(*args, cwd=ROOT, check=True):
    result = subprocess.run(['git', '-C', str(cwd), '--no-optional-locks', *args],
                            capture_output=True, text=True)
    if check and result.returncode:
        raise CompareError(f'git {" ".join(args)}: {result.stderr.strip()}')
    return result.stdout.strip() if result.returncode == 0 else None


def archive_for_commit(commit, cwd=ROOT):
    """Resolve the pinned archive for `commit` from its accepted-archives + compile-inputs."""
    fixtures = 'packages/game-engine/tests/fixtures'
    reg_raw = git('show', f'{commit}:{fixtures}/accepted-archives.json', cwd=cwd, check=False)
    if not reg_raw:
        return current_archive()
    reg = json.loads(reg_raw)
    if len(reg) != 1 or reg[0].get('cut') != 'r7':
        return current_archive()
    newest = reg[0]['manifest_sha256']
    listing = git('ls-tree', '--name-only', commit, f'{fixtures}/', cwd=cwd, check=False) or ''
    for rel in sorted(listing.splitlines()):
        if not Path(rel).name.startswith('compile-inputs-') or not rel.endswith('.json'):
            continue
        raw = git('show', f'{commit}:{rel}', cwd=cwd, check=False)
        if not raw:
            continue
        data = json.loads(raw)
        arch = data.get('archive', {})
        if arch.get('headerSha256') == newest and arch.get('sha256'):
            candidate = input_store() / arch['sha256']
            if candidate.is_file():
                return candidate
            raise CompareError(f'archive {arch.get("file", arch["sha256"])} for {commit[:12]} missing from {input_store()}')
    return current_archive()


def main_checkout(cwd=ROOT):
    common = Path(git('rev-parse', '--path-format=absolute', '--git-common-dir', cwd=cwd))
    return common.parent


def cache_root(cwd=ROOT):
    override = os.environ.get('MTG_CARD_COMPARE_CACHE')
    if override:
        return Path(override).resolve()
    return main_checkout(cwd) / 'generated/card-compare-cache'


def file_sha256(path):
    h = hashlib.sha256()
    with open(path, 'rb') as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b''):
            h.update(chunk)
    return h.hexdigest()


@contextlib.contextmanager
def locked(path):
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, 'a') as handle:
        fcntl.flock(handle, fcntl.LOCK_EX)
        yield


def compiler_tree_key(commit, archive_sha, cwd=ROOT):
    """Hash the git tree/blob OIDs of all compiler inputs at `commit` plus `archive_sha`."""
    parts = [f'archive={archive_sha}']
    for rel in COMPILER_KEY_PATHS:
        oid = git('rev-parse', f'{commit}:{rel}', cwd=cwd, check=False) or 'missing'
        parts.append(f'{rel}={oid}')
    return hashlib.sha256('\n'.join(parts).encode()).hexdigest()[:24]


def worktree_compiler_unchanged(base_commit, archive_sha, cwd=ROOT):
    """True when HEAD + working tree have zero changes vs base_commit in COMPILER_KEY_PATHS."""
    head_commit = git('rev-parse', 'HEAD', cwd=cwd)
    if compiler_tree_key(head_commit, archive_sha, cwd=cwd) != compiler_tree_key(base_commit, archive_sha, cwd=cwd):
        return False
    status = git('status', '--porcelain=v1', '--untracked-files=all', '--', *COMPILER_KEY_PATHS, cwd=cwd)
    return not status


def index_bulk_catalog(bulk_dir):
    """Return `{oracle_id: [name, sha256_of_definition]}` from bulk/catalog.json.
    Drops `provenance` (archive hash / parser revision) so an archive cut does
    not mark unchanged card definitions as changed."""
    catalog_path = Path(bulk_dir) / 'catalog.json'
    if not catalog_path.is_file():
        raise CompareError(f'missing {catalog_path}')
    data = json.loads(catalog_path.read_text(encoding='utf-8'))
    defs = data.get('definitions', [])
    items = defs.values() if isinstance(defs, dict) else defs
    cards = {}
    for entry in items:
        oid = entry.get('oracle_id') or entry.get('id')
        name = entry.get('name', oid)
        semantic = {k: v for k, v in entry.items() if k != 'provenance'} if isinstance(entry, dict) else entry
        canonical = json.dumps(semantic, sort_keys=True, separators=(',', ':'), ensure_ascii=False).encode('utf-8')
        cards[oid] = [name, hashlib.sha256(canonical).hexdigest()[:32]]
    return cards


def find_reusable_sweep_baseline(ckey, archive_sha, cwd=ROOT):
    """Check if generated/sweep-baselines already has a bulk catalog matching `ckey`."""
    sweeps = main_checkout(cwd) / 'generated/sweep-baselines'
    if not sweeps.is_dir():
        return None
    suffix = archive_sha[:12]
    for entry in sorted(sweeps.iterdir(), key=lambda p: p.stat().st_mtime, reverse=True):
        if not entry.is_dir() or suffix not in entry.name:
            continue
        complete = entry / 'complete.json'
        bulk = entry / 'bulk'
        if not complete.is_file() or not (bulk / 'catalog.json').is_file():
            continue
        try:
            rec = json.loads(complete.read_text(encoding='utf-8'))
            head = rec.get('head')
            if head and rec.get('archive_sha256') == archive_sha:
                if compiler_tree_key(head, archive_sha, cwd=cwd) == ckey:
                    return bulk
        except (OSError, ValueError, CompareError):
            continue
    return None


def build_base_index(commit, archive, archive_sha, ckey, croot, cwd=ROOT):
    """Build mtg-catalog (with build-id, skipping mtg-core/mtg-sim) for `commit` and run `build-ir`."""
    work = Path(tempfile.mkdtemp(prefix=f'{ckey}.partial-', dir=croot))
    try:
        source = work / 'source'
        source.mkdir()
        exported = subprocess.Popen(['git', '-C', str(cwd), 'archive', commit], stdout=subprocess.PIPE)
        subprocess.run(['tar', '-x', '-m', '-C', str(source)], stdin=exported.stdout, check=True)
        if exported.wait():
            raise CompareError(f'git archive {commit} failed')
        target = croot / '.target'
        env = {**os.environ, 'CARGO_TARGET_DIR': str(target)}
        env.setdefault('MTG_ENGINE_BUILD_SLOTS', '2')
        with locked(croot / '.target.lock'):
            build_cmd = [
                'sh', 'scripts/engine-env.sh',
                'cargo', 'build', '--locked', '-p', 'mtg-catalog', '--features', 'build-id', '--bin', 'mtg-catalog',
            ]
            res = subprocess.run(build_cmd, cwd=source, env=env, capture_output=True, text=True)
            if res.returncode != 0:
                raise CompareError(f'base mtg-catalog build failed for {commit[:12]}:\n{(res.stderr or res.stdout)[-800:]}')
            cat_copy = work / 'mtg-catalog'
            shutil.copy2(target / 'debug/mtg-catalog', cat_copy)
        bulk = work / 'bulk'
        res = subprocess.run([str(cat_copy), 'build-ir', str(archive), '--out', str(bulk)],
                             cwd=source, capture_output=True, text=True)
        if res.returncode != 0:
            raise CompareError(f'base build-ir failed for {commit[:12]}:\n{(res.stderr or res.stdout)[-800:]}')
        return index_bulk_catalog(bulk)
    finally:
        shutil.rmtree(work, ignore_errors=True)


def prune_cache(croot, keep):
    entries = sorted(
        (p for p in croot.iterdir() if p.is_dir() and (p / 'cards-index.json').is_file()),
        key=lambda p: p.stat().st_mtime,
        reverse=True,
    )
    for old in entries[keep:]:
        with open(croot / f'{old.name}.lock', 'a') as fh:
            try:
                fcntl.flock(fh, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                continue
            shutil.rmtree(old, ignore_errors=True)


def ensure_base_cache(ref, archive=None, keep=16, cwd=ROOT, allow_build=True, reuse_sweep=True):
    """Return `(index_dict, cache_hit_kind)` for `ref`."""
    commit = git('rev-parse', '--verify', f'{ref}^{{commit}}', cwd=cwd)
    archive = Path(archive).resolve() if archive else archive_for_commit(commit, cwd=cwd)
    archive_sha = file_sha256(archive)
    ckey = compiler_tree_key(commit, archive_sha, cwd=cwd)
    croot = cache_root(cwd)
    croot.mkdir(parents=True, exist_ok=True)
    entry_name = f'{ckey}-{archive_sha[:12]}'
    entry_dir = croot / entry_name
    index_file = entry_dir / 'cards-index.json'

    with locked(croot / f'{entry_name}.lock'):
        if index_file.is_file():
            try:
                data = json.loads(index_file.read_text(encoding='utf-8'))
                if data.get('version') == 2 and data.get('compiler_key') == ckey and data.get('archive_sha256') == archive_sha:
                    os.utime(entry_dir)
                    return data, 'cache'
            except (OSError, ValueError):
                pass

        reused_bulk = find_reusable_sweep_baseline(ckey, archive_sha, cwd=cwd) if reuse_sweep else None
        if reused_bulk is not None:
            cards = index_bulk_catalog(reused_bulk)
            source_kind = 'sweep-baseline'
        elif not allow_build:
            return None, 'missing'
        else:
            cards = build_base_index(commit, archive, archive_sha, ckey, croot, cwd=cwd)
            source_kind = 'built'

        record = {
            'version': 2,
            'head': commit,
            'compiler_key': ckey,
            'archive_sha256': archive_sha,
            'count': len(cards),
            'created': time.strftime('%FT%T%z'),
            'cards': cards,
        }
        tmp = Path(tempfile.mkdtemp(prefix=f'{entry_name}.write-', dir=croot))
        try:
            (tmp / 'cards-index.json').write_text(json.dumps(record, separators=(',', ':')), encoding='utf-8')
            if entry_dir.exists():
                shutil.rmtree(entry_dir, ignore_errors=True)
            tmp.rename(entry_dir)
        except BaseException:
            shutil.rmtree(tmp, ignore_errors=True)
            raise
    prune_cache(croot, keep)
    return record, source_kind


def write_diff_outputs(out_dir, result):
    out_dir.mkdir(parents=True, exist_ok=True)
    (out_dir / 'gained.txt').write_text(
        ''.join(f'{name}\n' for name, _ in result['gained']), encoding='utf-8'
    )
    (out_dir / 'lost.txt').write_text(
        ''.join(f'{name}\n' for name, _ in result['lost']), encoding='utf-8'
    )
    (out_dir / 'changed.txt').write_text(
        ''.join(f'{name}\t{oid}\n' for name, oid in result['changed']), encoding='utf-8'
    )
    (out_dir / 'compare.json').write_text(json.dumps(result, indent=2) + '\n', encoding='utf-8')


def read_refusal_reasons(bulk_dir):
    """Map `{oracle_id: "status: reason_code"}` from bulk/index.json when present."""
    index_path = Path(bulk_dir) / 'index.json'
    if not index_path.is_file():
        return {}
    data = json.loads(index_path.read_text(encoding='utf-8'))
    out = {}
    for row in data.get('rows', ()):
        oid = row.get('oracle_id')
        if not oid:
            continue
        status = row.get('status') or 'refused'
        code = row.get('reason_code') or row.get('reason') or ''
        out[oid] = f'{status}: {code}' if code else str(status)
    return out


def group_lost_by_reason(lost, reasons):
    """Group `(name, oid)` lost cards by compiler refusal reason, largest count first."""
    groups = {}
    for name, oid in lost:
        reason = reasons.get(oid, 'missing from archive')
        groups.setdefault(reason, []).append(name)
    return [
        {'reason': reason, 'count': len(names), 'sample': names[:5]}
        for reason, names in sorted(groups.items(), key=lambda kv: (-len(kv[1]), kv[0]))
    ]


def compare_head(base_ref, sim_bin, out_dir, archive=None, force=False, keep_bulk=False, cwd=ROOT):
    started = time.monotonic()
    out_dir = Path(out_dir).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)
    base_commit = git('rev-parse', '--verify', f'{base_ref}^{{commit}}', cwd=cwd)
    head_commit = git('rev-parse', 'HEAD', cwd=cwd)
    head_archive = Path(archive).resolve() if archive else current_archive()
    head_archive_sha = file_sha256(head_archive)
    base_archive = Path(archive).resolve() if archive else archive_for_commit(base_commit, cwd=cwd)
    base_archive_sha = file_sha256(base_archive)

    if not force and head_archive_sha == base_archive_sha and worktree_compiler_unchanged(base_commit, head_archive_sha, cwd=cwd):
        cached, hit = ensure_base_cache(base_commit, archive=base_archive, cwd=cwd, allow_build=False)
        count = cached['count'] if cached else None
        result = {
            'skipped': True,
            'reason': 'compiler inputs unchanged from base',
            'base': base_commit,
            'head': head_commit,
            'base_cache': hit,
            'main_count': count,
            'head_count': count,
            'gained': [],
            'lost': [],
            'lost_by_reason': [],
            'changed': [],
            'bulk_dir': None,
            'manifest_sha256': None,
            'secs': round(time.monotonic() - started, 2),
        }
        write_diff_outputs(out_dir, result)
        return result

    sim_path = Path(sim_bin).resolve()
    if not sim_path.is_file():
        raise CompareError(f'missing mtg-sim binary: {sim_path}')

    bulk_dir = out_dir / 'bulk'
    if bulk_dir.exists():
        shutil.rmtree(bulk_dir)

    def run_head_build_ir():
        cmd = [str(sim_path), 'build-ir', str(head_archive), '--out', str(bulk_dir)] if sim_path.name == 'mtg-catalog' else [str(sim_path), 'catalog', 'build-ir', str(head_archive), '--out', str(bulk_dir)]
        res = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
        if res.returncode != 0:
            raise CompareError(f'head build-ir failed:\n{(res.stderr or res.stdout)[-800:]}')
        (out_dir / 'bulk-build.json').write_text(res.stdout, encoding='utf-8')
        meta = json.loads(res.stdout)
        return index_bulk_catalog(bulk_dir), read_refusal_reasons(bulk_dir), meta.get('manifest_sha256')

    with ThreadPoolExecutor(max_workers=2) as pool:
        base_fut = pool.submit(ensure_base_cache, base_commit, base_archive, 16, cwd, True)
        head_fut = pool.submit(run_head_build_ir)
        base_rec, base_hit = base_fut.result()
        head_cards, refusal_reasons, manifest_sha = head_fut.result()

    base_cards = base_rec['cards']
    gained = sorted((head_cards[oid][0], oid) for oid in head_cards if oid not in base_cards)
    lost = sorted((base_cards[oid][0], oid) for oid in base_cards if oid not in head_cards)
    lost_by_reason = group_lost_by_reason(lost, refusal_reasons)
    changed = sorted((head_cards[oid][0], oid) for oid in head_cards
                     if oid in base_cards and head_cards[oid][1] != base_cards[oid][1])

    if not keep_bulk:
        shutil.rmtree(bulk_dir, ignore_errors=True)
        kept_bulk = None
    else:
        kept_bulk = str(bulk_dir)

    result = {
        'skipped': False,
        'base': base_commit,
        'head': head_commit,
        'base_cache': base_hit,
        'main_count': len(base_cards),
        'head_count': len(head_cards),
        'gained': gained,
        'lost': lost,
        'lost_by_reason': lost_by_reason,
        'changed': changed,
        'bulk_dir': kept_bulk,
        'manifest_sha256': manifest_sha,
        'secs': round(time.monotonic() - started, 2),
    }
    write_diff_outputs(out_dir, result)
    return result


def make_new_card_pods(bulk_dir, compare_path, out_dir, seat_counts=(2, 4, 6), seed=10000, max_pods=24):
    """Build deterministic Commander pods across `seat_counts` (default 2, 4, 6 players)
    covering every coverable eligible gained card at least once."""
    bulk = Path(bulk_dir)
    out = Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    cmp_data = json.loads(Path(compare_path).read_text(encoding='utf-8'))
    gained_ids = {oid for _, oid in cmp_data.get('gained', ())}

    index_data = json.loads((bulk / 'index.json').read_text(encoding='utf-8'))
    legal_ids = {
        row['oracle_id']
        for row in index_data.get('rows', ())
        if (row.get('facts', {}).get('legalities') or {}).get('commander') == 'legal'
    }
    cat_data = json.loads((bulk / 'catalog.json').read_text(encoding='utf-8'))
    defs = cat_data.get('definitions', [])
    if isinstance(defs, dict):
        defs = list(defs.values())

    basics = {}
    cards = []
    for d in defs:
        oid = d.get('oracle_id') or d.get('id')
        if legal_ids and oid not in legal_ids:
            continue
        ch = d.get('characteristics') or {}
        name = d.get('name', oid)
        if ch.get('basic'):
            if name in BASIC_BY_COLOR.values():
                basics[name] = oid
            continue
        ci = set(ch.get('color_identity') or ())
        kind = str(ch.get('kind') or '').lower()
        mc = ch.get('mana_cost') or {}
        mv = int(mc.get('generic') or 0) + len(mc.get('colored') or ())
        cards.append({
            'o': oid,
            'n': name,
            'ci': ci,
            'mv': mv,
            'land': kind == 'land',
            'cr': kind == 'creature',
            'leg': bool(ch.get('legendary')),
            'is_new': oid in gained_ids,
        })

    if len(basics) < 5:
        raise CompareError(f'missing basic lands in catalog (found {sorted(basics)})')
    commanders = [c for c in cards if c['leg'] and c['cr'] and len(c['ci']) >= 1 and c['mv'] <= 6]
    if not commanders:
        raise CompareError('no eligible legendary creature commanders in catalog')

    eligible_gained = [c for c in cards if c['is_new']]
    coverable = [g for g in eligible_gained if any(g['ci'] <= com['ci'] for com in commanders)]
    used = Counter()

    def build_deck(rng):
        unused_new = [c for c in eligible_gained if used[c['o']] == 0]
        scored = []
        for com in commanders:
            ci = com['ci']
            cov = sum(1 for g in unused_new if g['ci'] <= ci and g is not com) + (2 if com['is_new'] and used[com['o']] == 0 else 0)
            scored.append((cov, len(ci), rng.random(), com))
        scored.sort(key=lambda x: (x[0], x[1], x[2]), reverse=True)
        com = scored[0][3]
        ci = com['ci']
        eligible = [c for c in cards if c['ci'] <= ci and c is not com]

        def weight(c):
            return (500.0 if c['is_new'] else 1.0) / (1.0 + 3.0 * used[c['o']]) / (1.0 if c['mv'] <= 4 else 2.0)

        def pick(subpool, count):
            sub = list(subpool)
            picked = []
            new_first = [c for c in sub if c['is_new'] and used[c['o']] == 0]
            rng.shuffle(new_first)
            for c in new_first[:count]:
                picked.append(c)
                sub.remove(c)
            while len(picked) < count and sub:
                chosen = rng.choices(sub, [weight(x) for x in sub])[0]
                sub.remove(chosen)
                picked.append(chosen)
            return picked

        main = (
            pick([c for c in eligible if c['cr'] and not c['land']], 30)
            + pick([c for c in eligible if not c['cr'] and not c['land']], 27)
            + pick([c for c in eligible if c['land'] and c['is_new']], 8)
        )
        for c in main:
            used[c['o']] += 1
        used[com['o']] += 1
        rows = [{'oracle_id': com['o'], 'quantity': 1, 'role': 'commander'}]
        rows += [{'oracle_id': c['o'], 'quantity': 1, 'role': 'main'} for c in main]
        need = 99 - len(main)
        colors = sorted(ci) or ['G']
        for i, col in enumerate(colors):
            qty = need // len(colors) + (1 if i < need % len(colors) else 0)
            if qty > 0:
                rows.append({'oracle_id': basics[BASIC_BY_COLOR[col]], 'quantity': qty, 'role': 'main'})
        return rows

    seats_seq = tuple(seat_counts) or (2, 4, 6)
    pods = []
    for p in range(max_pods):
        seats = seats_seq[p % len(seats_seq)]
        rng = random.Random(seed + p)
        decks = [build_deck(rng) for _ in range(seats)]
        pod_path = out / f'new-cards-pod-{p}-{seats}p.json'
        pod_path.write_text(json.dumps({'decks': decks}), encoding='utf-8')
        pods.append({'file': str(pod_path), 'seats': seats})
        # Always produce at least one pod per requested table size, then stop once all coverable gained cards are placed.
        if len(pods) >= len(seats_seq) and all(used[g['o']] > 0 for g in coverable):
            break

    gained_included = sum(1 for c in eligible_gained if used[c['o']] > 0)
    if eligible_gained and gained_included == 0:
        raise CompareError(f'0 of {len(eligible_gained)} eligible gained cards could be placed into any new-card pod')
    return {
        'pods': pods,
        'gained_included': gained_included,
        'eligible_gained': len(eligible_gained),
        'total_gained': len(gained_ids),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest='cmd', required=True)

    p_base = sub.add_parser('ensure-base')
    p_base.add_argument('--ref', default='origin/main')
    p_base.add_argument('--archive', type=Path)
    p_base.add_argument('--keep', type=int, default=16)
    p_base.add_argument('--no-sweep-reuse', action='store_true')

    p_cmp = sub.add_parser('compare')
    p_cmp.add_argument('--base', default='origin/main')
    p_cmp.add_argument('--sim', required=True, type=Path)
    p_cmp.add_argument('--out', required=True, type=Path)
    p_cmp.add_argument('--archive', type=Path)
    p_cmp.add_argument('--force', action='store_true')
    p_cmp.add_argument('--keep-bulk', action='store_true')

    p_pods = sub.add_parser('make-new-card-pods')
    p_pods.add_argument('--bulk', required=True, type=Path)
    p_pods.add_argument('--compare', required=True, type=Path)
    p_pods.add_argument('--out-dir', required=True, type=Path)
    p_pods.add_argument('--seats', default='2,4,6', help='comma-separated table sizes (default 2,4,6)')
    p_pods.add_argument('--seed', type=int, default=10000)

    args = parser.parse_args()
    repo_cwd = Path.cwd() if (Path.cwd() / '.git').exists() else ROOT
    try:
        if args.cmd == 'ensure-base':
            rec, hit = ensure_base_cache(args.ref, archive=args.archive, keep=args.keep, cwd=repo_cwd, reuse_sweep=not args.no_sweep_reuse)
            print(json.dumps({
                'head': rec['head'],
                'compiler_key': rec['compiler_key'],
                'archive_sha256': rec['archive_sha256'],
                'count': rec['count'],
                'source': hit,
            }))
        elif args.cmd == 'compare':
            res = compare_head(args.base, args.sim, args.out, archive=args.archive,
                               force=args.force, keep_bulk=args.keep_bulk, cwd=repo_cwd)
            print(json.dumps({
                'skipped': res['skipped'],
                'reason': res.get('reason'),
                'base': res['base'],
                'head': res['head'],
                'base_cache': res['base_cache'],
                'main_count': res['main_count'],
                'head_count': res['head_count'],
                'gained_count': len(res['gained']),
                'lost_count': len(res['lost']),
                'lost_by_reason': res['lost_by_reason'],
                'changed_count': len(res['changed']),
                'lost_sample': [name for name, _ in res['lost'][:10]],
                'gained_sample': [name for name, _ in res['gained'][:10]],
                'bulk_dir': res['bulk_dir'],
                'manifest_sha256': res['manifest_sha256'],
                'secs': res['secs'],
            }))
        elif args.cmd == 'make-new-card-pods':
            seats = tuple(int(s) for s in args.seats.split(',') if s.strip())
            res = make_new_card_pods(args.bulk, args.compare, args.out_dir, seat_counts=seats, seed=args.seed)
            print(json.dumps(res))
    except CompareError as err:
        print(f'card-compare: FAILED: {err}', file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
