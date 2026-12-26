/** Synthetic host and table helpers shared by live decision and payment browser specs. */
import { type Page } from '@playwright/test';
import { expect, gotoJoin } from './shared-page.ts';
import { readFileSync } from 'node:fs';
import opening from '../current-opening.ts';
import type { Decision, SeatResume } from '@multiverse/game-server-sdk';

const catalog = JSON.parse(readFileSync(new URL('../../../game-engine/tests/fixtures/expected-match-ir.json', import.meta.url), 'utf8'));
const identity = { protocol_version: 2, match_id: opening.resume.match_id, engine_build_id: opening.resume.engine_build_id, server_build_id: opening.resume.server_build_id };

/** Mana as core lists it: one entry per color. */
const mana = (amounts: Record<string, string>) => Object.entries(amounts).map(([key, amount]) => ({ key, color: key as 'G', amount }));

/** Waits for finite entrance transitions on the live table to finish. */
export const settled = (page: Page) => page.evaluate(async () => {
  const ending = () => document.getAnimations().filter(a => a.effect?.getTiming().iterations !== Infinity && a.timeline === document.timeline);
  while (ending().some(a => a.playState === 'running')) await Promise.allSettled(ending().map(a => a.finished));
});

/** Menu item locator matching both menuitem and plain focusgroup button roles. */
export const menuItem = (page: Page, name: string | RegExp) => page.getByRole('menuitem', { name, exact: true }).or(page.getByRole('button', { name, exact: true }));

export type HostMode = 'room' | 'name' | 'discard' | 'payment' | 'produce' | 'board' | 'land' | 'priority' | 'attack' | 'block' | 'search' | 'scry' | 'put-back' | 'type' | 'divide' | 'split' | 'replace' | 'triggers' | 'target';

export interface HostOptions {
  signets?: boolean;
  /** The last source gives up the tapped card or the dual. */
  altar?: boolean;
  looked?: number;
  late?: boolean;
  floating?: boolean;
  refuse?: boolean;
  announce?: boolean;
  leaves?: boolean;
  tappers?: 'G';
  creatures?: boolean;
  reserve?: Record<string, string>;
  stop?: SeatResume['stop'];
  yard?: boolean;
  walker?: boolean;
}

/** Routes synthetic host endpoints over the opening capture and joins Seat 1 on the live table. */
export async function host(page: Page, mode: HostMode, options: HostOptions = {}) {
  // Cards without their printed facts: each shows by its live name.
  let read = { ...structuredClone(opening.resume), cards: [], ...options.stop && { lifecycle: { status: 'resource_paused' }, stop: options.stop } } as SeatResume;
  if (read.state.status !== 'available') throw Error('fixture');
  const hand = read.state.observation.view.objects.filter(object => object.zone.zone === 'hand' && object.owner === 0);
  const token = 'synthetic-current-decision';
  const base = { player: 0, token };
  const pick = { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0], min: 1, max: 1, repeat: false }], rules: [] } satisfies Decision['shape'];
  const announce: Decision = { ...base, reason: { reason: 'announce_x' }, candidates: [], shape: { shape: 'number', min: '1', max: '3' } };
  const request: Decision = mode === 'discard' ? { ...base, reason: { reason: 'resolve_card_choice' }, shape: { ...pick, slots: [{ ...pick.slots[0]!, min: 0 }] }, candidates: [{ candidate: 'object', object: hand[0]!.handle }] }
    : mode === 'payment' ? { ...base, reason: { reason: 'spend_mana', source: null }, candidates: [], shape: { shape: 'pay', cost: { generic: '9007199254740993', colored: ['U'] }, pool: mana({ U: '1', C: '9007199254740993' }), step: { step: 'spend', forced: { step: 'spend', units: [{ group: 0, amount: '1' }, { group: 1, amount: '9007199254740993' }] } } } }
    : mode === 'produce' ? { ...base, reason: { reason: 'mana', source: null }, candidates: [...hand.slice(0, 2).map(object => ({ candidate: 'action' as const, action: { action: 'activate_mana' as const, object: object.handle } })), ...hand.slice(2, options.tappers ? 4 : 3).map(object => ({ candidate: 'object' as const, object: object.handle }))],
      shape: { shape: 'pay', anchor: { anchor: 'stack', stack: 'synthetic-stack' }, cost: { generic: '2', colored: ['G'] }, pool: mana(options.reserve ?? {}), step: { step: 'produce', tap_payers: options.tappers ? [2, 3].map(candidate => ({ candidate, pays: [{ color: 'G' as const }, 'generic' as const].map(symbol => ({ via: 'convoke' as const, symbol })) })) : [{ candidate: 2, pays: [{ via: 'convoke', symbol: 'generic' }] }], tapped: [], sources: [0, 1].map(candidate => ({ candidate, options: [{ outputs: [[candidate ? 'G' : 'C']], reversible: true }] })), equivalent: false } } }
    : mode === 'board' ? { ...base, cancel: true, reason: { reason: 'mana', source: null }, candidates: hand.slice(1).map(object => ({ candidate: 'action' as const, action: { action: 'activate_mana' as const, object: object.handle } })),
      shape: { shape: 'pay', anchor: { anchor: 'stack', stack: 'synthetic-stack' }, cost: { generic: '2', colored: ['B'] }, pool: mana(options.reserve ?? {}), step: { step: 'produce', tap_payers: [], tapped: [], sources: (options.signets ? [0, 1, 3, 4] : [0, 1, 2, 3, 4, 5]).map(candidate => ({ candidate,
        options: options.signets && candidate > 2 ? [{ outputs: [['W', 'B']], reversible: true, cost: { generic: '1', colored: [] } }] : candidate === 5 ? [{ outputs: [['C']], reversible: true }, { outputs: [['W'], ['B']], effects: [{ effect: 'damage', amount: '1' }], reversible: false }]
          : [{ outputs: candidate === 4 ? [['W'], ['B']] : [['W']], reversible: true, ...candidate === 4 && { cost: { generic: '0', colored: [] }, hybrid: [{ colors: ['W', 'B'] as ['W', 'B'] }] } }] })), equivalent: false } } }
    : mode === 'land' ? { ...base, reason: { reason: 'priority' }, shape: pick, candidates: [{ candidate: 'action', action: { action: 'play_land', object: hand[0]!.handle } }] }
    : options.yard ? { ...base, reason: { reason: 'priority' }, shape: { ...pick, slots: [{ ...pick.slots[0]!, allowed: [0, 1, 2, 3, 4] }] }, candidates: [{ candidate: 'action', action: { action: 'pass' } }, ...hand.slice(1, 3).map(object => ({ candidate: 'action' as const, action: { action: 'cast' as const, card: object.handle } })), ...(['play_land', 'play_land_back_face'] as const).map(action => ({ candidate: 'action' as const, action: { action, object: hand[0]!.handle } }))], mana_hint: { kind: 'short_casts', candidates: [2] } }
    : mode === 'priority' ? { ...base, reason: { reason: 'priority' }, shape: { ...pick, slots: [{ ...pick.slots[0]!, allowed: [0, 1] }] }, candidates: [{ candidate: 'action', action: { action: 'pass' } }, { candidate: 'action', action: { action: 'play_land', object: hand[0]!.handle } }] }
    : mode === 'room' ? { ...base, reason: { reason: 'choose_value', kind: 'room' }, candidates: [0, 1].map(index => ({ candidate: 'instruction' as const, index })),
      shape: { ...pick, slots: [{ ...pick.slots[0]!, allowed: [0, 1] }] } }
    : mode === 'name' ? { ...base, reason: { reason: 'choose_value', kind: 'card_name' }, candidates: [{ candidate: 'object', object: hand[1]!.handle }], shape: { shape: 'name', filter: { without: ['land'] }, suggestions: [{ candidate: 0, name: 'Seen Card' }], fallback: 'Seen Card' } }
    : mode === 'attack' ? { ...base, reason: { reason: 'attackers' }, candidates: [{ candidate: 'object', object: hand[0]!.handle }, { candidate: 'object', object: hand[1]!.handle }, { candidate: 'player', player: 1 }, { candidate: 'player', player: 2 }],
      shape: { shape: 'declare', act: 'attack', rows: [{ subject: 0, allowed: [2, 3], most: 1, wants: 0, others: 0 }, { subject: 1, allowed: [3], most: 1, wants: 0, others: 0 }], pairs: [], ends: [], limits: [] } }
    : mode === 'target' ? { ...base, reason: { reason: 'targets', specs: [] }, candidates: [1, 2].map(player => ({ candidate: 'player' as const, player })), shape: { ...pick, slots: [{ ...pick.slots[0]!, allowed: [0, 1] }] } }
    : mode === 'block' ? { ...base, reason: { reason: 'blockers' }, candidates: [{ candidate: 'object', object: hand[0]!.handle }, { candidate: 'object', object: hand[1]!.handle }, { candidate: 'object', object: hand[2]!.handle }],
      shape: { shape: 'declare', act: 'block', rows: [{ subject: 0, allowed: [1, 2], most: 2, wants: 0, others: 0 }], pairs: [], ends: [], limits: [] } }
    : mode === 'search' ? { ...base, reason: { reason: 'search_library' }, candidates: hand.slice(1).map(object => ({ candidate: 'object' as const, object: object.handle })), shape: { ...pick, slots: [{ ...pick.slots[0]!, allowed: [0, 1, 2, 3, 4, 5], min: 0, max: 2 }] } }
    : mode === 'replace' ? { ...base, reason: { reason: 'replacement', affected: { entity: 'player', player: 0 } }, candidates: hand.slice(1, 3).map(object => ({ candidate: 'replacement' as const, choice: { kind: 'effect' as const, effect: `e-${object.handle}`, source: object.handle } })), shape: { ...pick, slots: [{ ...pick.slots[0]!, allowed: [0, 1] }] } }
    : mode === 'scry' ? { ...base, reason: { reason: 'library_partition', destination: 'bottom' }, candidates: hand.slice(1, 1 + (options.looked ?? 1)).map(object => ({ candidate: 'object' as const, object: object.handle })),
      shape: { ...pick, slots: [{ ...pick.slots[0]!, allowed: [...Array(options.looked ?? 1).keys()], min: 0, max: options.looked ?? 1 }] } }
    : mode === 'put-back' ? { ...base, reason: { reason: 'order_library_top' }, candidates: hand.slice(1, 4).map(object => ({ candidate: 'object' as const, object: object.handle })), shape: { shape: 'order', items: [0, 1, 2], min: 2, max: 2 } }
    : mode === 'triggers' ? { ...base, reason: { reason: 'order_triggers' }, candidates: [0, 1, 2, 3].map(i => ({ candidate: 'trigger' as const, trigger: `t${i}` })), shape: { shape: 'order', items: [0, 1, 2, 3], min: 4, max: 4 } }
    : mode === 'type' ? { ...base, reason: { reason: 'choose_value', kind: 'creature_type' }, candidates: ['Elf', 'Goblin', 'Human', 'Merfolk', 'Zombie', 'Angel', 'Dragon', 'Faerie', 'Giant', 'Knight', 'Soldier', 'Wizard'].map(kind => ({ candidate: 'creature_type' as const, kind })),
      shape: { ...pick, slots: [{ ...pick.slots[0]!, allowed: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], max: 1 }] } }
    : mode === 'divide' ? { ...base, reason: { reason: 'divide' }, candidates: [{ candidate: 'object', object: hand[0]!.handle }, { candidate: 'object', object: hand[1]!.handle }, { candidate: 'player', player: 1 }],
      shape: { shape: 'distribute', total: '4', default_amounts: ['1', '1', '1'], buckets: [0, 1, 2].map(candidate => ({ candidate, min: '1', max: '4' })), gates: [] } }
    : { ...base, cancel: true, reason: { reason: 'mana_color', source: hand[0]!.handle, amount: '3' }, candidates: (['W', 'U', 'B', 'R', 'G'] as const).map(color => ({ candidate: 'color' as const, color })),
      shape: { shape: 'distribute', total: '3', buckets: [0, 1, 2, 3, 4].map(candidate => ({ candidate, min: '0', max: '3' })), default_amounts: ['3', '0', '0', '0', '0'], gates: [] } };

  if (mode === 'search' || mode === 'scry') for (const object of hand.slice(1)) object.zone = { zone: 'library', owner: 0 } as never;
  if (options.yard) {
    for (const object of hand.slice(1, 3)) object.zone = { zone: 'graveyard', owner: 0 } as never;
    read.state.observation.view.players[0]!.graveyard = hand.slice(1, 3).map(object => object.handle);
    read.state.observation.view.players[0]!.hand_count -= 2;
  }
  if (mode !== 'discard' && mode !== 'payment' && mode !== 'produce') {
    read.state.observation.view.setup = null;
    read.state.observation.view.turn.step = (mode === 'attack' ? 'declare_attackers' : mode === 'block' ? 'declare_blockers' : 'precombat_main') as never;
  }
  if (mode === 'attack' || mode === 'split') hand[0]!.zone = { zone: 'battlefield' } as never;
  if (mode === 'attack' && options.creatures) hand[1]!.zone = { zone: 'battlefield' } as never;
  if (options.walker && request.shape.shape === 'declare') {
    read.state.observation.view.objects.push({ ...structuredClone(hand[2]!), handle: 'walker', owner: 1, controller: 1, zone: { zone: 'battlefield' } as never });
    request.candidates.push({ candidate: 'object', object: 'walker' });
    request.shape.rows[0]!.allowed.push(4);
  }
  if (options.altar && request.shape.shape === 'pay' && request.shape.step.step === 'produce') {
    const from = [0, 5].map(i => request.candidates.push({ candidate: 'object', object: hand[i]!.handle }) - 1);
    request.shape.step.sources.at(-1)!.options = [{ outputs: [['B']], reversible: false, effects: [{ effect: 'sacrifice', source: false }], takes: { count: 1, from } }];
  }
  if (mode === 'divide') for (const object of hand.slice(0, 2)) object.zone = { zone: 'battlefield' } as never;
  if (mode === 'name') Object.assign(hand[1]!, { zone: { zone: 'battlefield' }, controller: 1 });
  if (mode === 'replace') {
    Object.assign(hand[1]!, { zone: { zone: 'graveyard', owner: 0 } });
    read.state.observation.view.players[0]!.graveyard = [hand[1]!.handle];
    Object.assign(hand[2]!, { zone: { zone: 'battlefield' }, controller: 1 });
  }

  const name = mode === 'type' ? 'Creature type' : mode === 'search' ? 'Library' : mode === 'scry' ? 'Opt' : mode === 'put-back' ? 'Brainstorm' : 'Test';
  const submit = mode === 'attack' ? 'Attack' : mode === 'block' ? 'Block' : mode === 'search' ? 'Find' : mode === 'discard' ? 'Discard' : mode === 'put-back' ? 'Set order' : mode === 'triggers' ? 'Stack' : mode === 'divide' ? 'Deal damage' : 'Pay';
  const prompt = mode === 'type' ? 'Choose a creature type' : mode === 'search' ? 'Find up to 2 cards' : 'Choose';
  read.state.observation.decision_context = {
    name, prompt, submit,
    ...(request.cancel ? { cancel: 'Cancel cast' } : {}),
    ...(mode === 'triggers' ? { direction: 'resolves_last_first' as const } : {}),
    ...(mode === 'discard' ? { empty: 'Discard none' } : mode === 'search' ? { empty: 'Find nothing' } : mode === 'attack' ? { empty: 'No attacks' } : mode === 'block' ? { empty: 'No blocks' } : {}),
    ...(mode === 'attack' ? { slots: [{ name: 'Card 1', requirement: 'Card 1 must attack' }, { name: 'Card 2' }] } : {}),
    candidates: request.candidates.map((c, i) => ({
      text: mode === 'replace' ? `Card ${i + 1}: words for a wide bar, a list in a narrow one` : c.candidate === 'creature_type' ? c.kind : c.candidate === 'action' ? c.action.action : `Card ${i + 1}`,
      verb: mode === 'search' ? 'Find' : mode === 'discard' ? 'Discard' : 'Choose',
      ...(mode === 'replace' ? { source: { ability: 0, kind: 'effect', object: hand[i + 1]!.handle, oracle_id: hand[i + 1]!.oracle_id!, text: 'If one or more artifact tokens would be created under your control, those tokens plus an additional 1/1 colorless Thopter artifact creature token with flying are created instead. '.repeat(2) } } : {}),
      ...(mode === 'triggers' ? { ...(i !== 1 ? { text: 'Warden', ordinal: i || 1 } : {}), source: { ability: 0, kind: 'triggered' as const, object: hand[+(i !== 1)]!.handle, oracle_id: hand[+(i !== 1)]!.oracle_id!, text: 'You gain 1 life.' } } : {}),
      ...(mode === 'search' ? { group: { first: 0, count: request.candidates.length } } : {}),
    })),
  };
  read.state.observation.decision = request;
  if (mode === 'room') {
    read.state.observation.view.players[0]!.dungeon = { name: 'lost_mine_of_phandelver', room: 1 };
    read.state.observation.decision_context = { name: 'Dungeon Map', prompt: 'Choose the next room', candidates: [{ text: 'Storeroom' }, { text: 'Dark Pool' }] };
  }
  if (options.floating) Object.assign(read.state.observation.view.players[0]!, { mana: [{ key: 'U', color: 'U', amount: '1', emptying: true }] });
  if (options.reserve) read.state.observation.view.players[0]!.mana = mana(options.reserve);
  if (mode === 'board') {
    const [dual, talisman] = [hand[5]!, hand[6]!];
    for (const object of hand) object.zone = { zone: 'battlefield' } as never;
    hand[0]!.tapped = true;
    dual.characteristics!.subtypes = ['Plains', 'Swamp'];
    if (options.signets) hand[4]!.characteristics!.subtypes = ['Swamp'], hand[3]!.tapped = true;
    talisman.characteristics = { ...talisman.characteristics!, kind: 'artifact', basic: false, subtypes: [] };
    read.state.observation.view.players[0]!.hand_count = 0;
  }
  if (mode === 'produce' || mode === 'board') read.state.observation.view.stack = [{ handle: 'synthetic-stack', spell: catalog.definitions[0].oracle_id, controller: 0, cast_complete: false, targets: [] }];

  const taps = mode === 'produce' && !options.tappers ? [{ candidate: 2, pay: { via: 'convoke', symbol: 'generic' } }] : [];
  const plan = { kind: 'plan', anchor: { anchor: 'stack', stack: 'synthetic-stack' }, taps, activations: [{ source: hand[1]!.handle, option: 0, output: 0 }, { source: hand[0]!.handle, option: 0, output: 0, color: 'C' }] };
  const advice: Record<string, object> = mode === 'produce' ? { [token]: plan } : mode === 'board' ? {
    [token]: { ...plan, activations: [5, 1, 2].map((i, index) => ({ source: hand[i]!.handle, option: 0, output: index || options.signets || options.altar ? 0 : 1 })) },
  } : {};

  type Part = 'generic' | { color: string };
  type Step = { source: string; option: number; output?: number | undefined; pays?: { part?: Part; source?: string } };
  type Reserve = { mana: { group: number }; amount: string; pays: { part: Part } }[];
  const judge = (shape: Extract<Decision['shape'], { shape: 'pay' }>, staged: Step[], activations: Step[], reserve?: Reserve) => {
    if (shape.step.step !== 'produce') throw Error('fixture');
    const { generic, colored } = shape.cost;
    const open: Part[] = [...colored.map(color => ({ color })), ...Array<Part>(Number(generic)).fill('generic')];
    for (const part of [...staged.map(p => p.pays?.part), ...(reserve ?? []).map(p => p.pays.part)]) {
      const at = part ? open.findIndex(p => JSON.stringify(p) === JSON.stringify(part)) : 0;
      if (at < 0) return undefined;
      if (part) open.splice(at, 1);
    }
    const sources = shape.step.sources.map(({ candidate, options }) => { const c = request.candidates[candidate]; return { source: c?.candidate === 'action' && c.action.action === 'activate_mana' ? c.action.object : '', options }; });
    const count = (steps: Step[], picks: Reserve, tapped: typeof taps) => {
      const rows: ({ color: string | null; amount: string; from: object } | null)[] = colored.map(() => null), units: typeof rows = [], left: typeof rows = [];
      const spend = (color: string | null, from: object, part?: Part) => {
        const slot = colored.findIndex((c, i) => !rows[i] && c === color), row = { color, amount: '1', from };
        if (part !== 'generic' && slot >= 0) rows[slot] = row; else (units.length < Number(generic) ? units : left).push(row);
      };
      const waiting: { step: Step; colors: string[] }[] = [], funded: object[] = [];
      const add = (color: string, source: string, part?: Part) => {
        const owed = part ? undefined : waiting.pop(), from = { from: 'step', source };
        if (!owed) return spend(color, from, part);
        funded.push({ source: owed.step.source, paid: [{ color, amount: '1', from }] });
        for (const made of owed.colors) add(made, owed.step.source, waiting.length ? undefined : owed.step.pays?.part);
      };
      const pool = shape.pool.map(({ color, amount }, group) => ({ color, amount: Number(amount), from: { from: 'pool', group } }));
      for (const { mana: { group }, pays } of picks) { const mana = pool[group]!; spend(mana.color, mana.from, pays.part); mana.amount -= 1; }
      for (const step of steps) {
        const { outputs, cost } = sources.find(s => s.source === step.source)!.options[step.option]!, colors = outputs[step.output ?? 0]!;
        if (Number(cost?.generic)) waiting.push({ step, colors }); else for (const color of colors) add(color, step.source, step.pays?.part);
      }
      for (const { candidate } of tapped) spend(null, { from: 'tap', candidate }, 'generic');
      left.push(...pool.flatMap(({ amount, ...mana }) => amount ? [{ ...mana, amount: String(amount) }] : []));
      const remaining = { generic: String(Number(generic) - units.length), colored: colored.filter((_, i) => !rows[i]) };
      return { ...waiting.length && { funding: { source: waiting.at(-1)!.step.source, cost: { generic: '1', colored: [] }, paid: [] } }, covered: !waiting.length && remaining.generic === '0' && !remaining.colored.length, colored: rows, generic: units, funded, left, idle: [], remaining };
    };
    const picks = reserve ?? [], paid = count(staged, picks, []), fill: Step[] = [];
    for (const { source, option, output } of activations) if (!staged.some(p => p.source === source) && !count([...staged, ...fill], picks, taps).covered) fill.push({ source, option, output });
    const owes: Part[] = [...paid.remaining.colored.map(color => ({ color })), ...paid.remaining.generic === '0' ? [] : ['generic' as const]];
    const pays = (color: string) => owes.filter(part => part === 'generic' || part.color === color);
    // A source that only gives up another card is offered again while one is left.
    const free = sources.filter(s => { const used = staged.filter(p => p.source === s.source).length; return !used || used < (s.options[0]?.takes?.from?.length ?? 0); });
    return {
      paid, fill, taps, ...((fill.length || taps.length) && { projected: count([...staged, ...fill], picks, taps) }), fill_reserve: [],
      recommended: free.flatMap(({ source, options: [only, ...rest] }) => !rest.length && only?.outputs.length === 1 && !only.effects ? [{ source, option: 0, output: 0 }] : []),
      uses: [...free.flatMap(({ source, options }) => options.flatMap(({ outputs, effects }, option) => outputs.map((colors, output) => ({ mana: { from: 'step', source, option, output }, pays: pays(colors[0]!), funds: !!paid.funding,
        click: effects && options.length > 1 ? [] : pays(colors[0]!).filter(part => part !== 'generic' || options.length + outputs.length === 2) })))),
        ...paid.left.flatMap(m => m && 'from' in m.from && m.from.from === 'pool' ? [{ mana: m.from, pays: pays(m.color!), funds: false, click: pays(m.color!) }] : [])],
    };
  };

  const advised: unknown[] = [], consumed = new Set<string>(), commands: unknown[] = [], payments: unknown[] = [];
  let stops: { full: boolean; own: string[]; yields?: { until: { kind: string } }[] } | null = null;
  let answered = false;
  const passed: unknown[] = [], sentStops: { own: string[]; others: string[]; after: number }[] = [];
  let release = () => {}; const released = new Promise<void>(resolve => { release = resolve; });
  let wakeEvents: (() => void) | null = null;
  const notifyEvents = () => { const wake = wakeEvents; wakeEvents = null; wake?.(); };
  page.once('close', notifyEvents);
  let moved = false;
  const commit = async (command?: string) => {
    if (moved || read.state.status !== 'available') return;
    if (command) consumed.add(command);
    moved = true; read = structuredClone(read); read.next = String(BigInt(read.next) + BigInt(1));
    if (read.state.status === 'available' && options.leaves) { const { view } = read.state.observation; view.players.find(p => p.player === view.viewer)!.status = 'left'; }
    if (read.state.status === 'available') Object.assign(read.state.observation, { decision: options.leaves ? null : { ...options.announce ? announce : request, token: 'synthetic-next' } }).view.turn.step = 'postcombat_main' as never;
    if (options.announce && read.state.status === 'available') read.state.observation.decision_context!.candidates = [];
    notifyEvents();
    await released;
  };

  await page.route('**/client-config.json', route => route.fulfill({ json: { client_config_version: 1, server_origin: 'http://127.0.0.1:18741' } }));
  await page.route('**/v1/**', async route => {
    const incoming = route.request(), path = new URL(incoming.url()).pathname;
    if (path.endsWith('/resume')) { await route.fulfill({ json: read }); return; }
    if (path.endsWith('/events')) {
      const after = new URL(incoming.url()).searchParams.get('after') ?? read.next;
      if (read.state.status === 'available' && BigInt(after) >= BigInt(read.next)) await new Promise<void>(resolve => { wakeEvents = resolve; });
      if (page.isClosed()) return;
      const fresh = read.state.status === 'available' && BigInt(after) < BigInt(read.next) ? read.state.observation : null;
      await route.fulfill({ json: { protocol_version: 2, entries: fresh ? [{ cursor: read.next, publication: { kind: 'view_replaced', observation: fresh } }] : [], next: fresh ? read.next : after, has_more: false } }).catch(() => {}); return;
    }
    if (path.endsWith('/autopilot')) {
      const { pay, stops: sent, answer } = incoming.postDataJSON();
      if (pay) payments.push(pay);
      if (pay && options.late) await commit();
      stops = sent ?? stops;
      if (sent) sentStops.push({ own: sent.own, others: sent.others, after: commands.length });
      if (read.state.status !== 'available') throw Error('fixture');
      const view = read.state.observation.view;
      const why = !stops || stops.full || request.reason.reason !== 'priority' || answered ? null
        : stops.yields?.some(y => y.until.kind === 'turn') ? { kind: 'yield', until: { kind: 'turn', turn: view.turn.number } }
        : !stops.own.includes(view.turn.step) ? { kind: 'step' } : null;
      if (why && answer === request.token) {
        answered = true;
        passed.push({ turn: view.turn.number, step: view.turn.step, own: true, object: null, why, times: 1 });
      }
      await route.fulfill({ json: { protocol_version: 2, paying: !!pay, status: { yields: stops?.yields ?? [], stack: [], passed,
        ...(!answered && request.reason.reason === 'priority' && { open: { token: request.token, ...(options.floating && { floating: true }), verdict: why ? { verdict: 'pass', why } : { verdict: 'stop', why: { kind: 'stop' } } } }) } } }); return;
    }
    if (path.endsWith('/draft-check') && incoming.method() === 'POST') {
      const { expected_revision: revision, token, draft } = incoming.postDataJSON();
      const admissible = mode !== 'attack' || JSON.stringify(draft.picks) !== '[[3],[]]';
      await route.fulfill({ json: { protocol_version: 2, revision, token, admissible, gates_met: [], ...(admissible ? {} : { reason: 'Card 1 must attack.' }) } }); return;
    }
    if (path.endsWith('/payment-advice') && incoming.method() === 'POST') {
      const asked = JSON.parse(incoming.postData()!); advised.push(asked);
      const planned = advice[asked.token] as typeof plan | undefined;
      await route.fulfill({ json: { protocol_version: 2, revision: asked.expected_revision, token: asked.token, advice: planned ?? { kind: 'none' },
        ...(request.shape.shape === 'pay' && request.shape.step.step === 'produce' && { staged: judge(request.shape, asked.staged ?? [], planned?.activations ?? [], asked.reserve) }) } }); return;
    }
    if (path.endsWith('/commands') && incoming.method() === 'POST') {
      const body = incoming.postData()!, command = JSON.parse(body);
      const saved = () => page.evaluate(async () => {
        const db = await new Promise<IDBDatabase>((resolve, reject) => { const open = indexedDB.open('multiverse-command-journal', 1); open.onsuccess = () => resolve(open.result); open.onerror = () => reject(Error('journal')); });
        try { return await new Promise<string[]>((resolve, reject) => { const get = db.transaction('commands').objectStore('commands').getAll(); get.onsuccess = () => resolve(get.result.map(record => record.exactBody)); get.onerror = () => reject(Error('journal')); }); }
        finally { db.close(); }
      });
      if (read.state.status !== 'available') throw Error('fixture');
      if (command.command.kind === 'concede' || command.command.kind === 'go_on') { commands.push(command.command); await commit(); await route.fulfill({ json: { status: 'accepted', command_id: command.command_id } }); return; }
      await expect.poll(saved).toContain(body); expect(command.expected_revision).toBe(read.next); expect(command.command.token).toBe(read.state.observation.decision?.token);
      commands.push(command.command.answer);
      if (options.refuse) { await route.fulfill({ json: { status: 'rejected', reason: 'invalid_response', command_id: command.command_id } }); return; }
      const pay = command.command.answer.pay, shape = request.shape;
      if (pay?.step === 'tap' && shape.shape === 'pay' && shape.step.step === 'produce') {
        const due = [...shape.cost.colored, ...Array<string>(Number(shape.cost.generic)).fill('generic'), ...shape.step.tapped.map(({ pay }) => pay && typeof pay.symbol === 'object' && 'color' in pay.symbol ? pay.symbol.color : 'generic')];
        const tapped = pay.picks.map((p: { candidate: number; pay?: object }) => ({ pay: { via: 'convoke', symbol: { color: 'G' } }, ...p }));
        for (const { pay: { symbol } } of tapped) due.splice(due.indexOf(symbol.color ?? symbol), 1);
        request.shape = { ...shape, cost: { generic: String(due.filter(c => c === 'generic').length), colored: due.filter(c => c !== 'generic') as never }, step: { ...shape.step, tapped } };
        consumed.add(command.command_id);
        read = structuredClone(read); read.next = String(BigInt(read.next) + BigInt(1));
        if (read.state.status === 'available') read.state.observation.decision = Object.assign(request, { token: `synthetic-tap-${commands.length}` });
        notifyEvents();
      }
      if (options.late && commands.length === 1) await commit(command.command_id);
      await route.fulfill({ json: { status: 'accepted', command_id: command.command_id } }); return;
    }
    if (/\/commands\/[a-f0-9]{32}$/.test(path)) { const id = path.split('/').at(-1)!; await route.fulfill({ json: { command_id: id, status: { status: consumed.has(id) ? 'consumed_by_rules' : 'pending' } } }); return; }
    await route.fulfill({ status: 404, json: {} });
  });

  const join = async () => {
    notifyEvents();
    await gotoJoin(page);
    await page.getByLabel('Single-seat bootstrap file').setInputFiles({ name: 'synthetic-seat.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify({ ...identity, bootstrap_version: 1, server_origin: 'http://127.0.0.1:18741', viewer: 0, capability: 'a'.repeat(64) })) });
    await expect(page.getByRole('heading', { name: 'Connected, Seat 1', exact: true })).toBeVisible();
    await page.getByRole('link', { name: 'Open live table' }).click();
    await expect(page.getByRole('region', { name: 'Live table', exact: true })).toBeVisible();
  };
  await join();
  return { commands, payments, advised, release, passed, sentStops, join, handle: hand[0]!.handle, names: hand.map(object => object.handle) };
}
