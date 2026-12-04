#!/usr/bin/env python3
"""List every blocker of every commander-legal card, labelled by concept.

`run` probes this checkout (the `blocker_probe` test in mtg-compiler, which
reads cards through test-only hooks and changes nothing the compiler accepts)
and writes OUT/blockers.jsonl and OUT/summary.md. With `--base REF` it also
probes REF, caching that run in the main checkout's
generated/blocker-probe-cache/, and writes OUT/compare.md: blocker instances
removed and added per concept and per code. The probe is a diagnostic, not a
per-PR metric: use summary.md and compare.md to see where blockers cluster,
and blockers.jsonl to find example cards for a concept or code.

`label PROBE` relabels a raw probe file (after editing the concept table)
and `compare OLD NEW` compares two blockers.jsonl files. Both relabel with
the current table, so the two sides of a comparison always agree.

Concepts come from scripts/blocker-concepts.tsv; a code no row matches is
reported as `unlabelled`. Counts exclude suspected artifacts: a reference code
found only after the probe removed a sentence (which may have been its
antecedent). Within a block the probe still sees only the first lowering
failure past the removal depth, so "unblocked" counts are upper bounds."""
import argparse
import collections
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True

ROOT = Path(__file__).resolve().parents[1]
TABLE = ROOT / 'scripts/blocker-concepts.tsv'
DEFAULT_DECKS = ROOT / 'packages/game-engine/rl/data/poolb-decks.json'
PROBE_SOURCE = 'packages/game-engine/crates/compiler/src/blocker_probe.rs'
TEST = ['test', '-p', 'mtg-compiler', '--lib', 'coverage::blocker_probe::blocker_probe',
        '--', '--ignored', '--exact', '--nocapture']
REFERENCE_CONCEPTS = {'C01', 'C02'}


def git(*args, cwd=ROOT):
    return subprocess.check_output(['git', '-C', str(cwd), *args], text=True).strip()


def main_checkout():
    return Path(git('rev-parse', '--path-format=absolute', '--git-common-dir')).parent


def sha256(path):
    digest = hashlib.sha256()
    with open(path, 'rb') as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b''):
            digest.update(chunk)
    return digest.hexdigest()


@contextlib.contextmanager
def locked(path):
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, 'w') as handle:
        fcntl.flock(handle, fcntl.LOCK_EX)
        yield


class Table:
    """The ordered concept table; the first matching row labels a blocker."""

    def __init__(self, path=TABLE):
        self.titles, self.mechanics, self.rows = {}, set(), []
        for number, line in enumerate(Path(path).read_text().splitlines(), 1):
            if not line.strip() or line.startswith('#'):
                continue
            kind, concept, value = line.split('\t')
            if kind in ('concept', 'mechanic'):
                self.titles[concept] = value
                if kind == 'mechanic':
                    self.mechanics.add(concept)
            elif kind in ('artifact', 'code', 'error', 'text'):
                flags = re.I if kind == 'text' else 0
                self.rows.append((kind, concept, re.compile(value, flags)))
            else:
                raise SystemExit(f'{path}:{number}: unknown row kind {kind!r}')
        unknown = {c for kind, c, _ in self.rows if kind != 'artifact'} - set(self.titles)
        if unknown:
            raise SystemExit(f'{path}: rows name concepts without a title: {sorted(unknown)}')

    def code(self, code):
        """The concept of a compiler code, None for a probe artifact."""
        normal = code.lower().replace('account:account_', 'acct:').replace('vocabulary_', '')
        for kind, concept, pattern in self.rows:
            if kind in ('artifact', 'code') and pattern.search(normal):
                return None if kind == 'artifact' else concept
        return 'unlabelled'

    def grammar(self, text, error):
        for kind, concept, pattern in self.rows:
            if (kind == 'error' and pattern.search(error or '')) or (kind == 'text' and pattern.search(text)):
                return concept
        return 'unlabelled'


def blockers(record):
    """Every blocker of a raw probe record, unlabelled."""
    for line in record.get('grammar', []):
        yield {'layer': 'grammar', 'code': 'grammar:' + (line['error'] or '')[:80], 'face': line['face'],
               'line': line['line'], 'text': line['text'], 'error': line['error'], 'depth': 0}
    for blocker in record.get('card', []):
        yield {'layer': blocker['layer'], 'code': blocker['code'], 'face': None, 'line': None, 'text': None, 'depth': 0}
    for code in record.get('bindings', []):
        yield {'layer': 'resolver-binding', 'code': code, 'face': None, 'line': None, 'text': None, 'depth': 0}
    for block in record.get('blocks', []):
        for blocker in block['blockers']:
            row = {'layer': blocker['layer'], 'code': blocker['code'], 'face': block['face'], 'line': block['line'],
                   'text': block['text'], 'depth': blocker['depth']}
            if blocker.get('after_removing'):
                row['after_removing'] = blocker['after_removing']
            yield row


def labelled(rows, table):
    """Label and deduplicate each card's blockers in place."""
    for row in rows:
        seen, kept = set(), []
        for blocker in row['blockers']:
            key = (blocker['code'], blocker['face'], blocker['line'])
            if key in seen:
                continue
            seen.add(key)
            if blocker['layer'] == 'grammar':
                concept = table.grammar(blocker['text'], blocker.get('error'))
            else:
                concept = table.code(blocker['code'])
            blocker['concept'] = concept
            blocker['suspect_artifact'] = concept is None or (blocker['depth'] > 0 and concept in REFERENCE_CONCEPTS)
            kept.append(blocker)
        row['blockers'] = kept
        yield row


def read_jsonl(path):
    with open(path) as handle:
        header = json.loads(handle.readline())
        return header, [json.loads(line) for line in handle]


def counted(row):
    return [b for b in row['blockers'] if not b['suspect_artifact']]


def deck_usage(path):
    usage = collections.defaultdict(lambda: ([], 0))
    if path and Path(path).is_file():
        for deck in json.loads(Path(path).read_text())['decks']:
            for card in deck['cards']:
                decks, slots = usage[card['oracle_id']]
                usage[card['oracle_id']] = (decks + [deck['id']], slots + card['quantity'])
    return usage


def label(probe, out, table, decks):
    header, records = read_jsonl(probe)
    usage = deck_usage(decks)
    rows = []
    for record in records:
        decks_of, slots = usage[record['oracle_id']]
        rows.append({'oracle_id': record['oracle_id'], 'name': record['name'], 'legal': True,
                     'status': record['status'], 'poolb_decks': sorted(set(decks_of)), 'poolb_slots': slots,
                     'blockers': list(blockers(record))})
    rows = list(labelled(rows, table))
    out.mkdir(parents=True, exist_ok=True)
    with open(out / 'blockers.jsonl', 'w') as handle:
        handle.write(json.dumps({**header, 'concepts': table.titles}) + '\n')
        for row in rows:
            handle.write(json.dumps(row) + '\n')
    (out / 'summary.md').write_text(summary(header, rows, table))
    return rows


def concept_sets(rows):
    return {row['oracle_id']: frozenset(b['concept'] for b in counted(row)) for row in rows if counted(row)}


def summary(header, rows, table):
    sets = concept_sets(rows)
    instances, cards, only, plus_one = (collections.Counter() for _ in range(4))
    together = collections.defaultdict(collections.Counter)
    layers = collections.Counter()
    unlabelled = collections.Counter()
    examples = collections.defaultdict(list)
    for row in sorted(rows, key=lambda row: -row['poolb_slots']):
        for blocker in counted(row):
            instances[blocker['concept']] += 1
            layers[blocker['layer']] += 1
            if blocker['concept'] == 'unlabelled':
                unlabelled[blocker['code']] += 1
            if blocker['text'] and len(examples[blocker['concept']]) < 3 \
                    and all(name != row['name'] for name, _ in examples[blocker['concept']]):
                examples[blocker['concept']].append((row['name'], blocker['text']))
    for concepts in sets.values():
        for concept in concepts:
            cards[concept] += 1
            only[concept] += len(concepts) == 1
            plus_one[concept] += len(concepts) <= 2
            together[concept].update(concepts - {concept})
    lowered = sum(1 for row in rows if row['status'] == 'lowers')
    lines = [f"# Blocker probe summary\n",
             f"Archive sha256 `{header.get('archive_sha256')}`. Legal cards {len(rows)}: {lowered} lower, "
             f"{len(sets)} blocked (suspected artifacts excluded).\n",
             'Layers: ' + ', '.join(f'{layer} {n}' for layer, n in layers.most_common()) + '\n',
             '`*` marks per-mechanic residue. Only = the sole blocking concept; +1 = blocked by it and at most '
             'one other concept.\n',
             '| Concept | Title | Instances | Cards | Only | +1 | Co-occurs |', '| --- | --- | --- | --- | --- | --- | --- |']
    for concept, n in cards.most_common():
        star = '*' if concept in table.mechanics else ''
        title = table.titles.get(concept, 'no row in scripts/blocker-concepts.tsv matches')
        co = ', '.join(other for other, _ in together[concept].most_common(3))
        lines.append(f'| {concept}{star} | {title} | {instances[concept]} | {n} | {only[concept]} '
                     f'| {plus_one[concept]} | {co} |')
    if unlabelled:
        lines += ['', '## Unlabelled codes', ''] + [f'- `{code}` ×{n}' for code, n in unlabelled.most_common()]
    lines += ['', '## Examples', '']
    for concept, _ in cards.most_common():
        for name, text in examples[concept]:
            lines.append(f'- {concept} **{name}**: {text}')
    return '\n'.join(lines) + '\n'


def compare(old_path, new_path, table, top=15):
    """Markdown: blocker instances removed and added per concept and code."""
    tables = []
    for path in (old_path, new_path):
        _, rows = read_jsonl(path)
        for row in rows:
            for blocker in row['blockers']:
                blocker.pop('concept', None)
        tables.append({row['oracle_id']: row for row in labelled(rows, table)})
    old, new = tables

    def multiset(row):
        return collections.Counter((b['concept'], b['code']) for b in counted(row)) if row else collections.Counter()

    removed, added = collections.Counter(), collections.Counter()
    before, after = collections.Counter(), collections.Counter()
    for card in old.keys() | new.keys():
        was, now = multiset(old.get(card)), multiset(new.get(card))
        removed.update(was - now)
        added.update(now - was)
        before.update(was)
        after.update(now)
    blocked = [sum(1 for row in side.values() if counted(row)) for side in tables]
    unlabelled = lambda counter: sum(n for (concept, _), n in counter.items() if concept == 'unlabelled')
    by = lambda counter: collections.Counter({c: sum(n for (k, _), n in counter.items() if k == c) for c, _ in counter})
    lines = ['| | Before | After |', '| --- | --- | --- |',
             f'| Blocked legal cards | {blocked[0]} | {blocked[1]} |',
             f'| Blocker instances | {sum(before.values())} | {sum(after.values())} |',
             f'| Unlabelled instances | {unlabelled(before)} | {unlabelled(after)} |', '']
    if added:
        lines[-1:-1] = [f'| Unlabelled instances added | | {unlabelled(added)} |']
    if not (removed or added):
        return '\n'.join(lines + ['No blocker instances removed or added.']) + '\n'
    lines += ['| Concept | Before | After | Removed | Added |', '| --- | --- | --- | --- | --- |']
    removed_by, added_by, before_by, after_by = by(removed), by(added), by(before), by(after)
    for concept in sorted(removed_by.keys() | added_by.keys(), key=lambda c: -(removed_by[c] + added_by[c])):
        lines.append(f'| {concept} {table.titles.get(concept, "")[:48]} | {before_by[concept]} | {after_by[concept]} '
                     f'| {removed_by[concept]} | {added_by[concept]} |')
    for name, counter in (('removed', removed), ('added', added)):
        if counter:
            lines += ['', f'Codes {name} (top {top}):', ''] + \
                     [f'- {concept} `{code}` ×{n}' for (concept, code), n in counter.most_common(top)]
    return '\n'.join(lines) + '\n'


def probe_here(archive, out, only=None):
    env = {**os.environ, 'BLOCKER_PROBE_ARCHIVE': str(archive), 'BLOCKER_PROBE_OUT': str(out)}
    if only:
        env['BLOCKER_PROBE_ONLY'] = str(Path(only).resolve())
    subprocess.run(['sh', 'scripts/engine-dev.sh', *TEST], cwd=ROOT, env=env, check=True)


def probe_base(head, archive, root):
    """The cached raw probe of commit `head`, creating it on first use from an
    exported source tree. The build shares the sweep baselines' Cargo target
    and lock (see rework-baseline.py), so bases add no target of their own."""
    key = f'{head}-{sha256(archive)[:12]}'
    directory = root / key
    with locked(root / f'{key}.lock'):
        if (directory / 'probe.jsonl').is_file():
            return directory / 'probe.jsonl'
        if subprocess.run(['git', '-C', str(ROOT), 'cat-file', '-e', f'{head}:{PROBE_SOURCE}'],
                          stderr=subprocess.DEVNULL).returncode:
            raise SystemExit(f'{head} predates the blocker probe; pass a later --base')
        work = Path(tempfile.mkdtemp(prefix=f'{key}.partial-', dir=root))
        try:
            source = work / 'source'
            source.mkdir()
            exported = subprocess.Popen(['git', '-C', str(ROOT), 'archive', head], stdout=subprocess.PIPE)
            subprocess.run(['tar', '-x', '-m', '-C', str(source)], stdin=exported.stdout, check=True)
            if exported.wait():
                raise SystemExit(f'git archive {head} failed')
            target = main_checkout() / 'generated/sweep-baselines'
            env = {**os.environ, 'CARGO_TARGET_DIR': str(target / '.target'), 'BLOCKER_PROBE_ARCHIVE': str(archive),
                   'BLOCKER_PROBE_OUT': str(work / 'probe.jsonl')}
            with locked(target / '.target.lock'):
                subprocess.run(['sh', 'scripts/engine-env.sh', 'cargo', *TEST[:1], '--locked', *TEST[1:]], cwd=source, env=env, check=True)
            shutil.rmtree(source)
            work.rename(directory)
        except BaseException:
            shutil.rmtree(work, ignore_errors=True)
            raise
    prune(root)
    return directory / 'probe.jsonl'


def prune(root, keep=12):
    """Keep the most recently created base runs (each about 10 MB)."""
    runs = sorted((path for path in root.iterdir() if (path / 'probe.jsonl').is_file()),
                  key=lambda path: path.stat().st_mtime, reverse=True)
    for path in runs[keep:]:
        shutil.rmtree(path, ignore_errors=True)


def run(args):
    table = Table()
    if args.archive is None:
        sys.path.insert(0, str(ROOT / 'scripts'))
        from inputs import current_archive
        args.archive = current_archive()
    archive = args.archive.resolve()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    probe_here(archive, out / 'probe.jsonl', args.only)
    label(out / 'probe.jsonl', out, table, args.decks)
    head, dirty = git('rev-parse', 'HEAD'), bool(git('status', '--porcelain'))
    print(f'head {head}{" (uncommitted changes)" if dirty else ""}: {out / "blockers.jsonl"}, {out / "summary.md"}')
    if args.base:
        if args.only:
            raise SystemExit('--base compares whole-archive runs; drop --only')
        base = git('rev-parse', '--verify', f'{args.base}^{{commit}}')
        root = args.cache.resolve()
        if base == head and not dirty:
            cached = root / f'{base}-{sha256(archive)[:12]}'
            with locked(root / f'{cached.name}.lock'):
                cached.mkdir(parents=True, exist_ok=True)
                shutil.copy2(out / 'probe.jsonl', cached / 'probe.jsonl')
        base_probe = probe_base(base, archive, root)
        label(base_probe, out / 'base', table, args.decks)
        report = f'Blocker probe: base {base[:12]} → head {head[:12]}{" (uncommitted)" if dirty else ""}, ' \
                 f'archive {sha256(archive)[:12]}.\n\n' + compare(out / 'base/blockers.jsonl', out / 'blockers.jsonl', table)
        (out / 'compare.md').write_text(report)
        print(report)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest='command', required=True)
    probed = commands.add_parser('run', help='probe this checkout (and --base) and label the result')
    probed.add_argument('--archive', type=Path, default=None, help='AST archive (default: the current locked cut)')
    probed.add_argument('--out', type=Path, default=ROOT / 'generated/blocker-probe')
    probed.add_argument('--base', help='also probe this commit and write compare.md (e.g. origin/main)')
    probed.add_argument('--cache', type=Path, default=main_checkout() / 'generated/blocker-probe-cache')
    probed.add_argument('--decks', default=DEFAULT_DECKS, help='Pool B decks for usage columns')
    probed.add_argument('--only', help='file of oracle ids to probe (no --base)')
    labels = commands.add_parser('label', help='relabel a raw probe.jsonl into OUT')
    labels.add_argument('probe', type=Path)
    labels.add_argument('--out', type=Path, required=True)
    labels.add_argument('--decks', default=DEFAULT_DECKS)
    compared = commands.add_parser('compare', help='where blocker instances moved between two runs, per concept and code (diagnostic)')
    compared.add_argument('old', type=Path)
    compared.add_argument('new', type=Path)
    compared.add_argument('--top', type=int, default=15)
    args = parser.parse_args()
    if args.command == 'run':
        run(args)
    elif args.command == 'label':
        label(args.probe, args.out, Table(), args.decks)
        print(f'{args.out / "blockers.jsonl"}, {args.out / "summary.md"}')
    else:
        print(compare(args.old, args.new, Table(), args.top), end='')


if __name__ == '__main__':
    main()
