#!/usr/bin/env python3
"""Build data/bot-decks.json: 60-card decks for bots, beside the Commander precons.

usage: bot-decks.py PLAYABLE_JSON   (`mtg-server playable`, or a release's playable.json)

Two sources: the constructed decks Wizards sold, from the MTGJSON archive pinned
in inputs.lock.json, and our own lists in data/own-decks.txt. A deck is kept if
some format without commanders allows all of it today and at most MISSING of its
main-deck cards can't be played yet, which the host replaces with basic lands.
It names no format: the site asks the card data where it is legal. Ids start at
10,000, and a deck already in the file keeps its own. `kind` is the line under
a deck's name; `strong` decks are the ones a shuffled bot takes first."""
import json, re, sys, tarfile
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / 'scripts'))
from inputs import input_path  # noqa: E402

DECKS = 'AllDeckFiles-20261225.tar.xz'
ORACLE = 'oracle-source-6d478a565f622ff23d8373e31914fe5bcc141b521d5a2f4d23fcdfee90aa20f4.json'
OUT, OWN = (ROOT / 'packages/game/data' / name for name in ('bot-decks.json', 'own-decks.txt'))
MISSING, FIRST_ID = 8, 10_000
# In this order the strongest come first, which breaks ties in the site's list.
SOLD = ['Challenger Deck', 'Pioneer Challenger Deck', 'Event Deck', 'Modern Event Deck', 'Clash Pack', 'Premium Deck', 'Guild Kit',
        'Duel Deck', 'Planeswalker Deck', 'Starter Kit', 'Spellslinger Starter Kit', 'Challenge Deck', 'Game Night Deck',
        'Enhanced Deck', 'Advanced Deck', 'Intro Pack', 'Theme Deck']
STRONG = 5  # up to Clash Packs, and our own
RARITY = ['common', 'uncommon', 'rare', 'mythic']
LINE = re.compile(r'(\d+) (.+)')

playable = set(json.loads(Path(sys.argv[1]).read_bytes())['oracle_ids'])
rows = json.loads((ROOT / 'packages/game-engine/crates/contracts/formats.json').read_bytes())
formats = [row for row in rows if 'commanders' not in row]
oracle = {card['oracle_id']: card for card in json.loads(Path(input_path(ORACLE)).read_bytes()) if 'oracle_id' in card}
by_name = {}
for card in oracle.values():
    if any(status != 'not_legal' for status in card['legalities'].values()):
        for name in {card['name'], card['name'].split(' // ')[0]}:
            by_name.setdefault(name, card['oracle_id'])


def limit(card, row):
    if card['legalities'][row['legality']] == 'restricted':
        return 1
    text = card.get('oracle_text', '')
    return 99 if 'Basic' in card['type_line'] or 'A deck can have any number' in text else row['copies']


def fits(main, side, row):
    every = main + side
    size = sum(main.values())
    return (row['deck']['min'] <= size <= row['deck'].get('max', size) and sum(side.values()) <= 15  # CR 100.4a
            and all(oracle[i]['legalities'][row['legality']] in ('legal', 'restricted') and n <= limit(oracle[i], row)
                    for i, n in every.items()))


def deck(name, kind, strong, main, side, rarity, cover=None):
    spells = [i for i in main if 'Land' not in oracle[i]['type_line'].split(' // ')[0]]
    if any(i not in oracle for i in main + side) or not any(fits(main, side, row) for row in formats):
        return None
    if sum(n for i, n in main.items() if i not in playable) > MISSING:
        return None
    colors = {c for i in spells for c in oracle[i].get('color_identity', [])}
    cover = cover or max(spells, key=lambda i: (rarity[i], main[i], oracle[i]['name']))
    cards = lambda board: [{'oracle_id': i, 'quantity': n} for i, n in sorted(board.items(), key=lambda kv: oracle[kv[0]]['name'])]
    return {'name': name, 'kind': kind, 'strong': strong, 'cover': cover, 'colors': ''.join(c for c in 'WUBRG' if c in colors), 'cards': cards(main), 'sideboard': cards(side)}


def sold():
    found = []
    with tarfile.open(input_path(DECKS)) as archive:
        for member in archive:
            if not member.name.endswith('.json'):
                continue
            data = json.load(archive.extractfile(member))['data']
            if data['type'] not in SOLD or data.get('commander'):
                continue
            boards, rarity = (Counter(), Counter()), {}
            for board, key in zip(boards, ('mainBoard', 'sideBoard')):
                for card in data.get(key) or []:
                    oracle_id = card['identifiers'].get('scryfallOracleId')
                    board[oracle_id] += card['count']
                    rarity[oracle_id] = RARITY.index(card['rarity']) if card.get('rarity') in RARITY else 0
            if all(i in oracle for i in rarity) and (made := deck(
                    data['name'].removesuffix(f" - {data['type']}"), f"{data['type']}, {data['releaseDate'][:4]}", SOLD.index(data['type']) < STRONG, *boards, rarity)):
                found.append(((SOLD.index(data['type']), data['releaseDate'], member.name), made))
    return [made for _, made in sorted(found, key=lambda pair: pair[0])]


def own():
    """`# Format name`, cards, a blank line, sideboard. The first card is the cover."""
    decks = []
    for block in OWN.read_text().split('\n# ')[1:]:
        name, body = block.split('\n', 1)
        boards, cover = (Counter(), Counter()), None
        for board, part in zip(boards, body.strip().split('\n\n')):
            for count, card in LINE.findall(part):
                cover = cover or by_name[card]
                board[by_name[card]] += int(count)
        row = next(row for row in formats if name.startswith(row['name']))
        made = deck(name.strip().removeprefix(row['name'] + ' '), f"{row['name']} deck", True, *boards, {}, cover)
        if not made or not fits(*boards, row):
            raise SystemExit(f'{name}: not a legal, playable deck of its format')
        decks.append(made)
    return decks


ids = {(old['name'], old['kind']): old['id'] for old in json.loads(OUT.read_bytes())['decks']} if OUT.exists() else {}
following = max(ids.values(), default=FIRST_ID - 1)
decks, seen = [], set()
for made in own() + sold():
    key = json.dumps(made['cards'])
    label = (made['name'], made['kind'])
    if key in seen or label in {(d['name'], d['kind']) for d in decks}:
        continue
    seen.add(key)
    if label not in ids:
        following += 1
        ids[label] = following
    decks.append({'id': ids[label], **made})
OUT.write_text('{"decks":[\n' + ',\n'.join(json.dumps(d, ensure_ascii=False, separators=(',', ':')) for d in decks) + '\n]}\n')
boards = [(Counter({c['oracle_id']: c['quantity'] for c in d['cards']}), Counter({c['oracle_id']: c['quantity'] for c in d['sideboard']})) for d in decks]
print(len(decks), 'decks', {row['id']: sum(fits(*b, row) for b in boards) for row in formats})
