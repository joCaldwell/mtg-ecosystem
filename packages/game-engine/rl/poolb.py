#!/usr/bin/env python3
"""Build the Pool B snapshot (MTGJSON Commander precons) and join it to a coverage receipt.
usage: poolb.py MTGJSON_DIR RECORDS_TSV BLOCKERS_TSV OUT_DIR [ORACLE_ARCHIVE_JSONL]

With ORACLE_ARCHIVE_JSONL (e.g. generated/oracle-ast-phase1-r5.jsonl), every deck containing a card
whose Commander legality is not 'legal' in that archive (banned, not_legal, or absent) is excluded
and listed under snap['exclusion'] (direction 2026-11-27: remove decks with illegal cards)."""
import csv, hashlib, json, sys
from collections import Counter, defaultdict
from pathlib import Path
src, records, blockers, out = map(Path, sys.argv[1:5])
legal_src = Path(sys.argv[5]) if len(sys.argv) > 5 else None
out.mkdir(parents=True, exist_ok=True)
index = [x for x in json.loads((src / 'DeckList.json').read_text())['data'] if x['type'] == 'Commander Deck']
status = {r['oracle_id']: r for r in csv.DictReader(records.open(), delimiter='\t')}
codes = defaultdict(set)
for r in csv.DictReader(blockers.open(), delimiter='\t'): codes[r['oracle_id']].add(r['code'])
decks, skipped = [], []
for n, x in enumerate(sorted(index, key=lambda x: (x['releaseDate'], x['fileName'])), 1):
    d = json.loads((src / 'decks' / (x['fileName'] + '.json')).read_text())['data']
    cards = Counter(); names = {}; cmd = []
    for board, is_cmd in (('commander', True), ('mainBoard', False)):
        for c in d[board]:
            oid = c['identifiers'].get('scryfallOracleId')
            if not oid: continue
            cards[oid] += c['count']; names[oid] = c['name']
            if is_cmd: cmd.append(oid)
    total = sum(cards.values())
    if total != 100 or not cmd:
        skipped.append({'file': x['fileName'], 'total': total, 'commanders': len(cmd)}); continue
    decks.append({'id': n, 'name': f"{x['name']} ({x['code']})", 'file': x['fileName'], 'category': 'precon',
                  'release': x['releaseDate'], 'total_cards': total, 'unique_cards': len(cards),
                  'commanders': [names[o] for o in cmd],
                  'cards': [{'oracle_id': o, 'name': names[o], 'quantity': q, 'is_commander': o in cmd} for o, q in sorted(cards.items(), key=lambda kv: names[kv[0]])]})
# Held-out split: deterministic by hash of file name, about one deck in five; never tuned against results.
for d in decks: d['split'] = 'heldout' if int(hashlib.sha256(d['file'].encode()).hexdigest(), 16) % 5 == 0 else 'train'
exclusion = None
if legal_src:
    leg = {}
    with legal_src.open('rb') as f:
        next(f)
        for raw in f:
            r = json.loads(raw); leg[r['oracleIdentity']] = r['source']['legalities']['commander']
    kept, excluded = [], []
    for d in decks:
        bad = [{'name': c['name'], 'oracle_id': c['oracle_id'], 'commander': leg.get(c['oracle_id'], 'absent-from-snapshot')}
               for c in d['cards'] if leg.get(c['oracle_id']) != 'legal']
        (excluded.append({'id': d['id'], 'name': d['name'], 'file': d['file'], 'split': d['split'], 'illegal_cards': bad}) if bad else kept.append(d))
    decks = kept
    exclusion = {'rule': "Remove any deck containing a card whose Commander legality is not 'legal' in the frozen card data.",
                 'legalitySource': str(legal_src), 'excluded': excluded}
uniq = {c['oracle_id'] for d in decks for c in d['cards']}
snap = {'capturedAt': json.loads((src / 'DeckList.json').read_text())['meta']['date'], 'source': 'https://mtgjson.com/api/v5/DeckList.json',
        'deckCount': len(decks), 'uniqueCardCount': len(uniq), 'decks': decks}
if exclusion: snap['exclusion'] = exclusion
(out / 'poolb-decks.json').write_text(json.dumps(snap, indent=1))
ok = lambda o: status.get(o, {}).get('status') == 'lowered_validated'
rows = []; blocked_slots = Counter(); blocked_decks = Counter(); fam = Counter(); sole = Counter()
for d in decks:
    miss = [c for c in d['cards'] if not ok(c['oracle_id'])]
    rows.append({'name': d['name'], 'release': d['release'], 'split': d['split'], 'compiled': 100 - sum(c['quantity'] for c in miss), 'blocked_unique': len(miss)})
    for c in miss:
        blocked_slots[c['oracle_id']] += c['quantity']; blocked_decks[c['oracle_id']] += 1
name = {c['oracle_id']: c['name'] for d in decks for c in d['cards']}
for o, n in blocked_decks.items():
    cs = codes.get(o) or {status.get(o, {}).get('reason') or status.get(o, {}).get('status', 'missing-from-archive')}
    for c in cs: fam[c] += n
    if len(cs) == 1: sole[next(iter(cs))] += n
rep = {'records': str(records), 'decks': len(decks), 'skipped': skipped, 'unique_cards': len(uniq), 'unique_compiled': sum(map(ok, uniq)),
       'slots': 100 * len(decks), 'slots_compiled': sum(r['compiled'] for r in rows), 'complete_decks': sum(r['compiled'] == 100 for r in rows),
       'heldout': sum(d['split'] == 'heldout' for d in decks),
       'per_deck': sorted(rows, key=lambda r: -r['compiled']),
       'top_blocking_cards': [{'name': name[o], 'decks': n, 'status': status.get(o, {}).get('status', 'missing'), 'codes': sorted(codes.get(o, []))} for o, n in blocked_decks.most_common(60)],
       'top_blocker_codes': [{'code': c, 'deck_slots': n, 'sole': sole[c]} for c, n in fam.most_common(40)]}
(out / 'poolb-coverage.json').write_text(json.dumps(rep, indent=1))
print({k: rep[k] for k in ('decks', 'unique_cards', 'unique_compiled', 'slots', 'slots_compiled', 'complete_decks', 'heldout')}, 'skipped', len(skipped))
