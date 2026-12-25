#!/usr/bin/env python3
"""List every blocker of every commander-legal card, labelled by concept.

`run` builds this checkout's mtg-catalog (dev profile), runs `coverage`
and writes OUT/blockers.jsonl and OUT/summary.md from its blockers.tsv, one
row per blocker the compiler's probe finds. With `--base REF` it also labels
REF's coverage from the shared sweep baseline (scripts/rework-baseline.py,
cached per commit) and writes OUT/compare.md: blocker instances removed and
added per concept and per code. The probe is a diagnostic, not a per-PR
metric: use summary.md and compare.md to see where blockers cluster, and
blockers.jsonl to find example cards for a concept or code.

`label COVERAGE` relabels a coverage directory (after editing the concept
table) and `compare OLD NEW` compares two blockers.jsonl files. Both relabel
with the current table, so the two sides of a comparison always agree.

Concepts come from scripts/blocker-concepts.tsv (see scripts/blocker_labels.py);
a code no row matches is reported as `unlabelled`. Counts exclude suspected
artifacts. Within a block the probe sees only the first lowering failure past
its removal depth, so "unblocked" counts are upper bounds."""
import argparse
import collections
import json
from pathlib import Path
import shutil
import subprocess
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import blocker_labels  # noqa: E402
from blocker_labels import Table  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_DECKS = ROOT / 'packages/game-engine/rl/data/poolb-decks.json'


def git(*args):
    return subprocess.check_output(['git', '-C', str(ROOT), *args], text=True).strip()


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


def label(coverage, out, table, decks):
    """Label a coverage directory's commander-legal blockers into OUT/blockers.jsonl and OUT/summary.md."""
    coverage = Path(coverage)
    totals = json.loads((coverage / 'summary.json').read_text())
    names = dict(line.split('\t')[:2] for line in (coverage / 'records.tsv').read_text().splitlines()[1:])
    cards = collections.defaultdict(list)
    for blocker in blocker_labels.label(blocker_labels.read(coverage / 'blockers.tsv'), table):
        if blocker['commander_legal']:
            cards[blocker['oracle_id']].append(blocker)
    usage = deck_usage(decks)
    rows = [{'oracle_id': card, 'name': names.get(card, card), 'poolb_decks': sorted(set(usage[card][0])),
             'poolb_slots': usage[card][1], 'blockers': blockers} for card, blockers in cards.items()]
    header = {'archive_sha256': totals.get('archive_sha256'), 'legal': totals.get('commander_legal'),
              'lowered': totals.get('lowered_validated'), 'concepts': table.titles}
    out.mkdir(parents=True, exist_ok=True)
    with open(out / 'blockers.jsonl', 'w') as handle:
        handle.write(json.dumps(header) + '\n')
        for row in rows:
            handle.write(json.dumps(row) + '\n')
    (out / 'summary.md').write_text(summary(header, rows, table))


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
            if len(examples[blocker['concept']]) < 3 \
                    and all(name != row['name'] for name, _ in examples[blocker['concept']]):
                examples[blocker['concept']].append((row['name'], blocker['code']))
    for concepts in sets.values():
        for concept in concepts:
            cards[concept] += 1
            only[concept] += len(concepts) == 1
            plus_one[concept] += len(concepts) <= 2
            together[concept].update(concepts - {concept})
    lines = [f"# Blocker probe summary\n",
             f"Archive sha256 `{header.get('archive_sha256')}`. Legal cards {header.get('legal')}: "
             f"{header.get('lowered')} lower, {len(sets)} blocked (suspected artifacts excluded).\n",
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
        for name, code in examples[concept]:
            lines.append(f'- {concept} **{name}**: `{code}`')
    return '\n'.join(lines) + '\n'


def compare(old_path, new_path, table, top=15):
    """Markdown: blocker instances removed and added per concept and code."""
    tables = []
    for path in (old_path, new_path):
        _, rows = read_jsonl(path)
        for row in rows:
            row['blockers'] = list(blocker_labels.label(row['blockers'], table))
        tables.append({row['oracle_id']: row for row in rows})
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


def coverage_here(archive, out, only=None):
    """This checkout's coverage of `archive` (dev build) in OUT/coverage."""
    shutil.rmtree(out / 'coverage', ignore_errors=True)
    subprocess.run(['sh', 'scripts/engine-dev.sh', 'build', '-p', 'mtg-catalog', '--bin', 'mtg-catalog'],
                   cwd=ROOT, check=True)
    target = subprocess.check_output(['sh', 'scripts/engine-env.sh', 'printenv', 'CARGO_TARGET_DIR'],
                                     cwd=ROOT, text=True).strip()
    command = [str(Path(target) / 'debug/mtg-catalog'), 'coverage', str(archive), '--out', str(out / 'coverage')]
    if only:
        command += ['--only-oracle-ids', str(Path(only).resolve())]
    subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.DEVNULL)
    return out / 'coverage'


def coverage_base(base, archive):
    """REF's whole-archive coverage from the shared sweep baseline."""
    ensured = subprocess.check_output(['sh', 'scripts/engine-env.sh', 'python3', '-B', 'scripts/rework-baseline.py',
                                       'ensure', '--ref', base, '--archive', str(archive)], cwd=ROOT, text=True)
    return json.loads(ensured)['coverage']


def run(args):
    table = Table()
    if args.archive is None:
        from inputs import current_archive
        args.archive = current_archive()
    archive = args.archive.resolve()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    label(coverage_here(archive, out, args.only), out, table, args.decks)
    head, dirty = git('rev-parse', 'HEAD'), bool(git('status', '--porcelain'))
    print(f'head {head}{" (uncommitted changes)" if dirty else ""}: {out / "blockers.jsonl"}, {out / "summary.md"}')
    if args.base:
        if args.only:
            raise SystemExit('--base compares whole-archive runs; drop --only')
        base = git('rev-parse', '--verify', f'{args.base}^{{commit}}')
        label(coverage_base(base, archive), out / 'base', table, args.decks)
        report = f'Blocker probe: base {base[:12]} → head {head[:12]}{" (uncommitted)" if dirty else ""}.\n\n' + \
            compare(out / 'base/blockers.jsonl', out / 'blockers.jsonl', table)
        (out / 'compare.md').write_text(report)
        print(report)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest='command', required=True)
    probed = commands.add_parser('run', help='label this checkout\'s coverage (and --base\'s)')
    probed.add_argument('--archive', type=Path, default=None, help='AST archive (default: the current locked cut)')
    probed.add_argument('--out', type=Path, default=ROOT / 'generated/blocker-probe')
    probed.add_argument('--base', help='also label this commit\'s coverage and write compare.md (e.g. origin/main)')
    probed.add_argument('--decks', default=DEFAULT_DECKS, help='Pool B decks for usage columns')
    probed.add_argument('--only', help='file of oracle ids to cover (no --base)')
    labels = commands.add_parser('label', help='relabel a coverage directory into OUT')
    labels.add_argument('coverage', type=Path)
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
        label(args.coverage, args.out, Table(), args.decks)
        print(f'{args.out / "blockers.jsonl"}, {args.out / "summary.md"}')
    else:
        print(compare(args.old, args.new, Table(), args.top), end='')


if __name__ == '__main__':
    main()
