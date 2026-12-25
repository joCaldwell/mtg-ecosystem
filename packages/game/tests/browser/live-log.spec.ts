import { type Locator, type Page } from '@playwright/test';
import { expect, gotoJoin, test } from './shared-page.ts';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import type { Observation, SeatResume, StreamPage, VisibleTableEvent } from '@multiverse/game-server-sdk';
import { PRESENTATION_PRODUCER_SHA256, PRESENTATION_SCHEMA_SHA256 } from '../../node_modules/@multiverse/game-server-sdk/generated/presentation-identity.ts';
import opening from '../current-opening.ts';

// A synthetic game over the permitted opening capture: its cards (Plains,
// Isamaru, Yargle and Multani) move between zones across five turns. Proves
// what the log derives from consecutive committed views, never that core
// would publish this game.
test.use({ trace: 'off', screenshot: 'off', video: 'off' });
const catalog = JSON.parse(readFileSync(new URL('../../../game-engine/tests/fixtures/expected-match-ir.json', import.meta.url), 'utf8'));
const deck = { commanders: [catalog.definitions[0].oracle_id], cards: [{ oracle_id: catalog.definitions[0].oracle_id, count: 99 }] };
const printed = JSON.parse(readFileSync(new URL('../../fixtures/foundations-opening/presentation.json', import.meta.url), 'utf8'));
const presentation = Buffer.from(JSON.stringify(printed));
const presentationSha = createHash('sha256').update(presentation).digest('hex');
// LOG_SHOTS=<dir> saves review screenshots.
const shots = process.env.LOG_SHOTS;
type View = Observation['view'];
type VisibleObject = View['objects'][number];
type Step = { observation: Observation; events: VisibleTableEvent[] };

/** Look up a visible fixture object by its current handle. */
const find = (view: View, handle: string) => view.objects.find((o) => o.handle === handle)!;
/** A card leaves its zone and arrives as a new object (CR 400.7). */
const move = (view: View, handle: string, to: string, zone: VisibleObject['zone']) => { const o = find(view, handle); o.handle = to; o.zone = zone; };
/** Put the fixture spell on an empty stack. */
const cast = (view: View, handle: string, to: string, controller: number) => {
  move(view, handle, to, { zone: 'stack' });
  view.stack = [{ spell: to, controller, cast_complete: true, targets: [], handle: null }];
};
/** Resolve the only spell onto the battlefield. */
const resolve = (view: View, handle: string, to: string) => { view.stack = []; move(view, handle, to, { zone: 'battlefield' }); };

/** The opening, then a game: each step is one committed view and its visible events. */
function game(read: SeatResume & { state: { status: 'available' } }): Step[] {
  const views: Step[] = [];
  let events: Step['events'] = [];
  let current = read.state.observation;
  const step = (edit: (view: View) => void) => {
    const next = structuredClone(current);
    next.decision = null;
    next.decision_context = null;
    events = [];
    edit(next.view);
    // A live view always carries its events, `[]` included; none would read as a gap.
    views.push({ observation: next, events });
    current = next;
  };
  const turn = (view: View, number: number, player: number, round: number) => {
    view.turn = { number, round, step: 'precombat_main', lands_played: 0, schedule: { begun: [{ phase: 'beginning', added: false }, { phase: 'precombat_main', added: false }], to_come: [] } };
    view.active = view.turn_owner = view.priority = player;
    view.combat = [];
  };
  const draw = (view: View, player: number) => { view.players[player]!.hand_count += 1; view.players[player]!.library_count -= 1; events.push({ kind: 'drawn', player, count: '1' }); };
  const plains = (view: View) => find(view, 'v0-o1');
  step((v) => { for (const p of v.setup!.players) p.kept = p.player !== 1; v.setup!.players[1]!.mulligans_taken = 1; });
  step((v) => { v.setup!.players[1]!.kept = true; v.setup!.phase = 'bottom'; });
  step((v) => { v.setup = null; turn(v, 1, 0, 1); });
  step((v) => { move(v, 'v0-o2', 'g-p1', { zone: 'battlefield' }); v.players[0]!.hand_count -= 1; v.turn.lands_played = 1; });
  step((v) => cast(v, 'v0-o0', 'g-i1', 0));
  step((v) => resolve(v, 'g-i1', 'g-i2'));
  step((v) => { turn(v, 2, 1, 1); draw(v, 1); cast(v, 'v0-o8', 'g-y1', 1); });
  step((v) => resolve(v, 'g-y1', 'g-y2'));
  step((v) => { turn(v, 3, 0, 2); draw(v, 0); v.objects.push({ ...structuredClone(plains(v)), handle: 'g-d1' }); });
  step((v) => { move(v, 'g-d1', 'g-p2', { zone: 'battlefield' }); v.players[0]!.hand_count -= 1; v.turn.lands_played = 1; });
  step((v) => { v.turn.step = 'declare_attackers'; v.combat = [{ attacker: 'g-i2', defender: 1, blocked: false, blockers: [] }]; });
  step((v) => { v.turn.step = 'combat_damage'; v.players[1]!.life = '38'; });
  step((v) => {
    turn(v, 4, 2, 2); draw(v, 2); cast(v, 'v0-o9', 'g-j1', 2);
    v.random_outcomes = [{ id: 0, kind: 'dice', player: 2, turn: 4, source: { kind: 'triggered', object: 'g-j1', oracle_id: find(v, 'g-j1').oracle_id }, dice: [{ sides: 20, natural: 14 }] }];
  });
  step((v) => resolve(v, 'g-j1', 'g-j2'));
  step((v) => { turn(v, 5, 0, 3); draw(v, 0); v.objects.push({ ...structuredClone(plains(v)), handle: 'g-d2' }); });
  step((v) => { move(v, 'g-d2', 'g-p3', { zone: 'battlefield' }); v.players[0]!.hand_count -= 1; v.turn.lands_played = 1; });
  return views;
}

async function host(page: Page) {
  const read = structuredClone(opening.resume) as SeatResume;
  if (read.state.status !== 'available') throw Error('fixture');
  const { protocol_version, match_id, engine_build_id, server_build_id, catalog_sha256 } = read;
  const identity = { protocol_version, match_id, engine_build_id, server_build_id, catalog_sha256 };
  const publications: StreamPage['entries'] = [];
  let wakeEvents: (() => void) | null = null;
  const notifyEvents = () => { const wake = wakeEvents; wakeEvents = null; wake?.(); };
  page.once('close', notifyEvents);
  const publish = (observation: Observation, events: Step['events'] = []) => {
    publications.push({ cursor: String(BigInt(read.next) + BigInt(publications.length + 1)), publication: { kind: 'view_replaced', observation, events } });
    notifyEvents();
  };
  const seat = read as SeatResume & { state: { status: 'available' } }, steps = game(seat);
  for (const { observation, events } of steps) publish(observation, events);
  await page.route('**/client-config.json', route => route.fulfill({ json: { client_config_version: 1, server_origin: 'http://127.0.0.1:18741' } }));
  await page.route(`**/presentation/${presentationSha}.json`, route => route.fulfill({ body: presentation, contentType: 'application/json' }));
  await page.route('**/v1/**', async route => {
    const url = new URL(route.request().url()), path = url.pathname;
    if (path.endsWith('/manifest')) { await route.fulfill({ json: { ...identity, profile: opening.profile, decks: [deck, deck, deck, deck], starting_player: 0 } }); return; }
    if (path.endsWith('/presentation')) {
      await route.fulfill({ json: { catalog_sha256, path: `/presentation/${presentationSha}.json`, presentation_schema_sha256: PRESENTATION_SCHEMA_SHA256,
        presentation_sha256: presentationSha, presentation_version: 1, producer_sha256: PRESENTATION_PRODUCER_SHA256 } }); return;
    }
    if (path.endsWith('/resume')) { await route.fulfill({ json: read }); return; }
    if (path.endsWith('/events')) {
      const after = url.searchParams.get('after') ?? read.next;
      if (!publications.some((item) => BigInt(item.cursor) > BigInt(after))) {
        await new Promise<void>(resolve => { wakeEvents = resolve; });
      }
      if (page.isClosed()) return;
      const entries = publications.filter((item) => BigInt(item.cursor) > BigInt(after));
      await route.fulfill({ json: { protocol_version, entries, next: entries.at(-1)?.cursor ?? after, has_more: false } }).catch(() => {}); return;
    }
    // Every answer is accepted and used.
    if (path.endsWith('/commands')) { await route.fulfill({ json: { status: 'accepted', command_id: route.request().postDataJSON().command_id } }); return; }
    if (path.includes('/commands/')) { await route.fulfill({ json: { command_id: path.split('/').at(-1), status: { status: 'consumed_by_rules' } } }); return; }
    await route.fulfill({ status: 404, json: {} });
  });
  await gotoJoin(page);
  await page.getByLabel('Single-seat bootstrap file').setInputFiles({ name: 'synthetic-seat.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify({ ...identity, bootstrap_version: 1, server_origin: 'http://127.0.0.1:18741', viewer: 0, capability: 'a'.repeat(64) })) });
  await expect(page.getByRole('heading', { name: 'Connected, Seat 1', exact: true })).toBeVisible();
  await page.getByRole('link', { name: 'Open live table' }).click();
  return { publish, last: () => publications.at(-1)!.publication as Extract<StreamPage['entries'][number]['publication'], { kind: 'view_replaced' }> };
}

test('the Log tab reads the game from its committed views, by turn and seat', async ({ page }, info) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { publish, last } = await host(page);
  await expect(page.getByText('Round 3', { exact: false }).first()).toBeVisible();
  const log = page.getByRole('button', { name: 'Log', exact: true });
  const effects = page.getByRole('button', { name: /^Effects: / });
  await expect(log).toHaveAttribute('aria-expanded', 'false');
  await log.click();
  await expect(log).toHaveAttribute('aria-expanded', 'true');
  const panel = page.locator(`[id="${await log.getAttribute('aria-controls')}"]`);
  await expect(panel).toHaveAttribute('aria-label', 'Log');
  // Turns group into rounds around the table, each player's turn a row in
  // its round; past rounds fold to a row each, the newest round and turn open.
  const button = (label: string) => panel.getByRole('button', { name: new RegExp(`^${label}`) });
  const under = async (row: Locator) => panel.locator(`[id="${await row.getAttribute('aria-controls')}"]`);
  const turnIn = async (n: number, label: string) => (await under(button(`Round ${n}`))).getByRole('button', { name: new RegExp(`^${label}`) });
  for (const label of ['Opening', 'Round 1', 'Round 2']) await expect(button(label)).toHaveAttribute('aria-expanded', 'false');
  await expect(button('Round 3')).toHaveAttribute('aria-expanded', 'true');
  await expect(await turnIn(3, 'You')).toHaveAttribute('aria-expanded', 'true');
  await expect(panel).toContainText('Drew Plains');
  await expect(panel).toContainText('Played Plains');
  const shoot = async (name: string) => { if (shots && info.project.name === 'chromium') { await page.waitForTimeout(400); await page.screenshot({ path: `${shots}/${name}.png` }); } };
  // Every turn open, as a busy game reads.
  for (const label of ['Opening', 'Round 1', 'Round 2']) await button(label).click();
  await expect(await turnIn(1, 'Seat 2')).toHaveAttribute('aria-expanded', 'true');
  await expect(await turnIn(2, 'Seat 3')).toHaveAttribute('aria-expanded', 'true');
  for (const n of [1, 2]) await (await turnIn(n, 'You')).click();
  await expect(panel).toContainText('Cast Isamaru, Hound of Konda from the command zone');
  await expect(panel).toContainText(/from the command zone\s*Resolved/);
  await expect(panel).toContainText(/You\s*Kept 7Seat 2/);
  // A seat's own turn reads its lines under its label, unnamed, its draws a count;
  // its run in another's turn is named once on its colour.
  const seat2 = await under(await turnIn(1, 'Seat 2'));
  await expect(seat2).toContainText('Drew a card');
  await expect(seat2.getByRole('group', { name: 'Seat 2' })).toHaveCount(0);
  await expect(panel.getByRole('group', { name: 'Seat 2' }).filter({ hasText: 'Lost 2 life (38)' })).toHaveCount(1);
  await expect(panel).toContainText('Cast Yargle and Multani from the command zone');
  await expect(panel).toContainText('Attacked Seat 2 with Isamaru, Hound of Konda');
  await expect(panel).toContainText('Rolled a d20: 14');
  await shoot('live-log-open');
  // A folded turn keeps its row: only the heading remains.
  for (const label of ['Opening', 'Round 1', 'Round 3']) await button(label).click();
  const third = button('Round 2');
  await third.click();
  await expect(third).toHaveAttribute('aria-expanded', 'false');
  await shoot('live-log-folded');

  // Opening Effects takes the panel; opening Log takes it back.
  await effects.click();
  await expect(effects).toHaveAttribute('aria-expanded', 'true');
  await expect(log).toHaveAttribute('aria-expanded', 'false');
  await log.click();
  await expect(effects).toHaveAttribute('aria-expanded', 'false');
  // Effects beginning never take the panel from the open log.
  const next = structuredClone(last().observation);
  next.view.effects = [{ kind: 'player_rule', handle: 'fx-life', origin: { source: { announced: 'g-i2', current: 'g-i2' }, oracle_id: next.view.objects.find((o) => o.handle === 'g-i2')!.oracle_id, controller: 0 },
    text: 'Can’t gain life', affects: 'Seat 2', players: [1], duration: { duration: 'indefinite' }, mark: { icon: 'nolife', tone: 'bad' }, player_rule: { does: 'can’t gain life', solo_capital: true } }];
  publish(next);
  await expect(page.getByRole('button', { name: 'Effects: 1', exact: true })).toHaveAttribute('aria-expanded', 'false');
  await expect(log).toHaveAttribute('aria-expanded', 'true');
  // The view that changed nothing else adds no line.
  await expect(panel.getByText('Played Plains')).toHaveCount(1);
});

test('a round of bot spells shows them in a row, then lists them until the viewer acts on their own turn', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { publish, last } = await host(page);
  await expect(page.getByText('Round 3', { exact: false }).first()).toBeVisible();
  const list = page.getByRole('region', { name: 'Actions since your last turn' });
  // What the game's start listed goes with a click.
  await list.getByRole('button').first().click();
  await expect(list).toHaveCount(0);
  const act = (edit: (next: Observation) => void, ...events: Step['events']) => { const next = structuredClone(last().observation); edit(next); publish(next, events); };
  for (const [card, handle, result] of [['g-j2', 'one', 'resolved'], ['g-i2', 'two', 'resolved'], ['g-y2', 'three', 'countered']] as const) {
    act(({ view }) => { view.active = view.turn_owner = 1; cast(view, card, handle, 1); }, { kind: 'pushed', handle, controller: 1, spell: handle });
    act(({ view }) => resolve(view, handle, `${handle}-done`), { kind: 'departed', handle, outcome: result === 'countered' ? { result, by: 'x' } : { result }, destination: { zone: 'battlefield' }, successor: `${handle}-done` });
  }
  const ask = (token: string, owner: number) => act((next) => {
    next.view.priority = 0;
    next.view.active = next.view.turn_owner = owner;
    next.decision = { player: 0, token, reason: { reason: 'priority' }, candidates: [{ candidate: 'action', action: { action: 'pass' } }],
      shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0], min: 1, max: 1, repeat: false }], rules: [] } };
    next.decision_context = { name: 'Test', prompt: 'Choose', candidates: [{ text: 'pass', verb: 'Choose' }] } as never;
  });
  ask('asked', 1);
  const pass = page.getByRole('button', { name: 'Pass', exact: true });
  // The same card twice is one in the row. No question while it stands.
  await expect(page.locator('[data-cast-row] [data-cast]')).toHaveCount(2);
  await expect(pass).toHaveCount(0);
  await expect(pass).toBeVisible();
  await expect(page.locator('[data-cast-row]')).toHaveCount(0);
  await expect(list.getByRole('group', { name: 'Seat 2' }).getByRole('button')).toHaveCount(2);
  await expect(list.getByRole('button', { name: 'Isamaru, Hound of Konda, ×2' })).toBeVisible();
  await list.getByRole('button', { name: 'Yargle and Multani, Countered' }).focus();
  await expect(page.locator('[data-play-popup]')).toBeVisible();
  // A pass on a bot's turn keeps it, one on your own turn puts it away.
  await pass.click();
  await expect(pass).toHaveCount(0);
  await expect(list.getByRole('button')).toHaveCount(2);
  ask('own', 0);
  await expect(list.getByRole('button')).toHaveCount(2);
  await pass.click();
  await expect(list).toHaveCount(0);
  // A click on bare felt skips the round, what the bots have yet to cast too: that goes straight to the list.
  const again = (card: string, handle: string) => act((next) => { next.decision = next.decision_context = null; next.view.stack = []; next.view.active = next.view.turn_owner = 1; cast(next.view, card, handle, 1); }, { kind: 'pushed', handle, controller: 1, spell: handle });
  again('one-done', 'four');
  await expect(page.locator('[data-cast-row] [data-cast]')).toHaveCount(1);
  await page.getByRole('group', { name: /battlefield$/i }).first().click({ position: { x: 4, y: 4 } });
  await expect(page.locator('[data-cast-row]')).toHaveCount(0);
  await page.evaluate(() => new MutationObserver(() => { if (document.querySelector('[data-cast-row]')) document.body.dataset.rowSeen = ''; }).observe(document.body, { childList: true, subtree: true }));
  again('three-done', 'five');
  await expect(list.getByRole('button')).toHaveCount(2);
  await expect(page.locator('body')).not.toHaveAttribute('data-row-seen');
});

test("an opponent's combat lands damage before the next spell", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await page.setViewportSize({ width: 2560, height: 1440 });
  const { publish, last } = await host(page);
  const show = (step: 'beginning_combat' | 'declare_attackers', attackers: string[]) => {
    const next = structuredClone(last().observation);
    next.view.active = next.view.turn_owner = 1;
    next.view.turn.step = step;
    next.view.combat = attackers.map((attacker) => ({ attacker, defender: 0, blocked: false, blockers: [] }));
    if (attackers.length) next.combat_forecast = [{ player: 0, blocks: false, result: { damage: '3', life: '37', poison_added: '0', poison: '0' } }];
    publish(next);
  };
  await expect(page.getByText('Round 3', { exact: false }).first()).toBeVisible();
  show('beginning_combat', []);
  show('declare_attackers', ['g-y2']);
  await expect(page.getByRole('group', { name: /^Attacking you/ })).toBeVisible();

  // The spell stands for under 100 ms, less than a poll's wait, so the page keeps what it showed.
  await page.evaluate(() => {
    const shown: string[] = [], label = (start: string) => document.querySelector(`button[aria-label^="${start}"]`)?.getAttribute('aria-label')?.match(/\d+/)?.[0] ?? '0';
    new MutationObserver(() => {
      const now = `life ${label('You life')}, stack ${label('Stack, ')}`;
      if (shown.at(-1) !== now) { shown.push(now); document.body.dataset.shown = shown.join('; '); }
    }).observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ['aria-label'] });
  });

  // One host page after no blocks. A later spell changes the same seat's life.
  const hit = structuredClone(last().observation);
  hit.view.turn.step = 'combat_damage';
  hit.combat_forecast = [];
  hit.view.players[0]!.life = '37';
  publish(hit, [{ kind: 'batch', cause: { kind: 'combat' } }, { kind: 'life_changed', player: 0, previous: '40', current: '37' }]);
  const spell = structuredClone(hit);
  spell.view.combat = [];
  spell.view.turn.step = 'postcombat_main';
  cast(spell.view, 'g-j2', 'heal', 1);
  publish(spell, [{ kind: 'pushed', handle: 'heal', controller: 1, spell: 'heal' }]);
  const done = structuredClone(spell);
  resolve(done.view, 'heal', 'healed');
  done.view.players[0]!.life = '39';
  publish(done, [{ kind: 'resolving', handle: 'heal', passed: [1, 2, 3, 0] },
    { kind: 'life_changed', player: 0, previous: '37', current: '39' },
    { kind: 'departed', handle: 'heal', outcome: { result: 'resolved' }, destination: { zone: 'battlefield' }, successor: 'healed' }]);
  await expect(page.locator('body')).toHaveAttribute('data-shown', /life 37, stack 0; life 37, stack 1; (?:life 37, stack 0; )?life 39, stack 0$/);
});

