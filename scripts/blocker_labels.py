"""Label coverage blockers by concept (scripts/blocker-concepts.tsv).

`mtg-sim catalog coverage` writes blockers.tsv: one row per blocker of each
unsupported card, found by the compiler's blocker probe. `label` adds each
row's concept and whether it is a suspected artifact: a code an `artifact`
row names, or a reference code found only after the probe removed a sentence
(which may have been its antecedent). scripts/rework-baseline.py writes the
labelled rows as blocker-labels.tsv beside the daily coverage, and
scripts/blocker-probe.py summarises and compares them."""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]
TABLE = ROOT / 'scripts/blocker-concepts.tsv'
REFERENCE_CONCEPTS = {'C01', 'C02'}
COLUMNS = ['oracle_id', 'commander_legal', 'kind', 'face', 'block', 'code', 'depth', 'after_removing', 'primary']
LABELS = ['concept', 'suspect_artifact']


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


def layer(code):
    """The compiler layer a blocker code comes from."""
    if code.startswith('account:'):
        return 'resolver-account'
    if code.startswith('ref:'):
        return 'resolver-binding'
    if code.startswith('composition') or 'kernel' in code or 'kir_' in code:
        return 'checker'
    return 'engine' if code.startswith('cell:') else 'lowering'


def read(path):
    """The rows of a coverage blockers.tsv."""
    lines = Path(path).read_text().splitlines()
    if not lines or lines[0].split('\t') != COLUMNS:
        raise SystemExit(f'{path}: not an every-blocker coverage file (expected columns {COLUMNS})')
    rows = []
    for line in lines[1:]:
        row = dict(zip(COLUMNS, line.split('\t'), strict=True))
        row.update(commander_legal=row['commander_legal'] == 'true', depth=int(row['depth']),
                   primary=row['primary'] == 'true', layer=layer(row['code']))
        rows.append(row)
    return rows


def label(rows, table):
    """Each row with its concept and suspected-artifact flag; a card's repeated
    code in one block is kept once."""
    seen = set()
    for row in rows:
        key = (row['oracle_id'], row['face'], row['block'], row['code'])
        if key in seen:
            continue
        seen.add(key)
        concept = table.code(row['code'])
        yield {**row, 'concept': concept,
               'suspect_artifact': concept is None or (row['depth'] > 0 and concept in REFERENCE_CONCEPTS)}


def write(rows, path):
    text = lambda value: '-' if value is None else str(value).lower() if isinstance(value, bool) else str(value)
    lines = ['\t'.join(COLUMNS + LABELS)]
    lines += ['\t'.join(text(row[column]) for column in COLUMNS + LABELS) for row in rows]
    Path(path).write_text('\n'.join(lines) + '\n')


def label_coverage(directory):
    """Write DIRECTORY/blocker-labels.tsv beside a coverage blockers.tsv; a
    commit whose coverage predates every-blocker rows gets none."""
    path = Path(directory) / 'blockers.tsv'
    if path.read_text().split('\n', 1)[0].split('\t') == COLUMNS:
        write(label(read(path), Table()), Path(directory) / 'blocker-labels.tsv')
