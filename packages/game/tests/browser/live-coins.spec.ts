import { expect, test } from '@playwright/test';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import type { Observation, SeatResume, StreamPage, VisibleTableEvent } from '@multiverse/game-server-sdk';
import { PRESENTATION_PRODUCER_SHA256, PRESENTATION_SCHEMA_SHA256 } from '../../node_modules/@multiverse/game-server-sdk/generated/presentation-identity.ts';
import opening from '../current-opening.ts';

// A synthetic observation for display coverage. Printed facts and art come
// directly from the engine's frozen Scryfall source record.
const frozen = JSON.parse(readFileSync(new URL('../../../game-engine/tests/fixtures/cards/2c63e4e1-89d2-4bc6-a232-94e75c4b1c8a.json', import.meta.url), 'utf8'));
const card = frozen.source;
const handle = 'v0-o150';
const catalog = JSON.parse(readFileSync(new URL('../../../game-engine/tests/fixtures/expected-match-ir.json', import.meta.url), 'utf8'));
const deck = { commanders: [catalog.definitions[0].oracle_id], cards: [{ oracle_id: catalog.definitions[0].oracle_id, count: 99 }] };
const shots = process.env.COIN_SHOTS;

test.use({ trace: 'off', screenshot: 'off', video: 'off', reducedMotion: 'no-preference' });

test('a published lost call queues beside its source or under the seat strip', async ({ page }, info) => {
  await page.clock.install();
  await page.setViewportSize({ width: 1440, height: 900 });
  const read = structuredClone(opening.resume) as SeatResume;
  if (read.state.status !== 'available') throw Error('Expected a permitted fixture');
  const observation = read.state.observation;
  const view = observation.view;
  view.setup = null;
  view.turn.step = 'upkeep';
  observation.decision = null;
  observation.decision_context = null;
  view.objects.push({ handle, oracle_id: card.oracle_id, names: [card.name], zone: { zone: 'battlefield' },
    controller: 1, owner: 1, attack_ready: false, marked_damage: '0', tapped: false,
    characteristics: { basic: false, colors: [], kind: 'artifact', legendary: false,
      mana_cost: { colored: [], generic: '0' }, power: null, toughness: null, subtypes: [] } });
  const outcome = (id: number): NonNullable<Observation['view']['random_outcomes']>[number] => ({
    id, kind: 'coin', player: id === 2 ? 2 : 1, turn: view.turn.number,
    source: { kind: 'triggered', object: handle, oracle_id: card.oracle_id },
    coins: [{ heads: id === 2, call: id === 2 ? 'tails' : 'heads', won: false }],
  });
  view.random_outcomes = [outcome(0)];
  const { protocol_version, match_id, engine_build_id, server_build_id, catalog_sha256 } = read;
  const identity = { protocol_version, match_id, engine_build_id, server_build_id, catalog_sha256 };
  const metadata = JSON.parse(readFileSync(new URL('../../fixtures/foundations-opening/presentation.json', import.meta.url), 'utf8'));
  metadata.cards.push({
    oracle_id: card.oracle_id, printing_id: card.id, source_sha256: frozen.sourceSha256, ability_mapping: 'unavailable',
    faces: [{ face_index: 0, name: card.name, image_url: card.image_uris.normal, oracle_text: card.oracle_text,
      type_line: card.type_line, mana_cost: card.mana_cost }],
  });
  const presentation = JSON.stringify(metadata);
  const digest = createHash('sha256').update(presentation).digest('hex');
  const publications: StreamPage['entries'] = [];
  let wakeEvents: (() => void) | null = null;
  const notifyEvents = () => { const wake = wakeEvents; wakeEvents = null; wake?.(); };
  page.once('close', notifyEvents);
  function publish(ids: number[], update?: (next: Observation) => void, events: VisibleTableEvent[] = []) {
    const next = structuredClone(observation);
    next.view.random_outcomes = [outcome(0), ...ids.map(outcome)];
    update?.(next);
    const cursor = String(BigInt(read.next) + BigInt(publications.length + 1));
    publications.push({ cursor, publication: { kind: 'view_replaced', observation: next, events } });
    notifyEvents();
  }

  await page.route('**/client-config.json', (route) => route.fulfill({ json: {
    client_config_version: 1, server_origin: 'http://127.0.0.1:18741',
  } }));
  await page.route(`**/presentation/${digest}.json`, (route) => route.fulfill({ body: presentation, contentType: 'application/json' }));
  await page.route('**/v1/**', async (route) => {
    const url = new URL(route.request().url()), path = url.pathname;
    if (path.endsWith('/manifest')) return route.fulfill({ json: {
      ...identity, profile: opening.profile, decks: [deck, deck, deck, deck], starting_player: 0,
    } });
    if (path.endsWith('/presentation')) return route.fulfill({ json: {
      catalog_sha256, path: `/presentation/${digest}.json`, presentation_schema_sha256: PRESENTATION_SCHEMA_SHA256,
      presentation_sha256: digest, presentation_version: 1, producer_sha256: PRESENTATION_PRODUCER_SHA256,
    } });
    if (path.endsWith('/resume')) return route.fulfill({ json: read });
    if (path.endsWith('/events')) {
      const after = url.searchParams.get('after') ?? read.next;
      if (!publications.some((item) => BigInt(item.cursor) > BigInt(after))) {
        await new Promise<void>(resolve => { wakeEvents = resolve; });
      }
      if (page.isClosed()) return;
      const entries = publications.filter((item) => BigInt(item.cursor) > BigInt(after));
      return route.fulfill({ json: { protocol_version, entries, next: entries.at(-1)?.cursor ?? after, has_more: false } }).catch(() => {});
    }
    return route.fulfill({ status: 404, json: {} });
  });

  await page.goto('/join');
  await page.getByLabel('Single-seat bootstrap file').setInputFiles({
    name: 'synthetic-seat.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify({
      ...identity, bootstrap_version: 1, server_origin: 'http://127.0.0.1:18741', viewer: 0, capability: 'a'.repeat(64),
    })),
  });
  await expect(page.getByRole('heading', { name: 'Connected, Seat 1', exact: true })).toBeVisible();
  await page.getByRole('link', { name: 'Open live table' }).click();

  const panel = page.getByRole('region', { name: 'Coin flip' });
  const seat = page.getByRole('button', { name: "Show Seat 2's board" });
  await seat.click();
  await expect(panel).toHaveCount(0);
  // A life change from this flip cannot give away its result.
  view.players[0]!.life = '37';
  publish([1], undefined, [{ kind: 'life_changed', player: 0, previous: '40', current: '37' }]);
  await expect(panel.getByText('Flipping…')).toBeVisible();
  await expect(page.getByRole('button', { name: /^You life 40\b/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /^You life 37\b/ })).toBeVisible();
  expect(await panel.getByText('Flipping…').isVisible()).toBe(false);
  await expect(panel.getByText('Tails', { exact: true })).toBeVisible();
  await expect(panel.getByText('called heads', { exact: true })).toBeVisible();
  await expect(panel.getByText('Lost', { exact: true })).toBeVisible();
  await expect(page.getByRole('status').filter({ hasText: 'Mana Crypt, Seat 2, Tails, called heads, Lost' })).toHaveCount(1);
  if (shots && info.project.name === 'chromium') await page.screenshot({ path: `${shots}/live-card.png` });

  // A later outcome waits while this panel has focus.
  await panel.focus();
  publish([1, 2]);
  await expect(panel).toBeFocused();
  await page.clock.fastForward(4500);
  await expect(panel).toBeVisible();
  await seat.click();
  await expect(panel.getByText('called tails', { exact: true })).toBeVisible();
  await expect(panel.getByText('Lost', { exact: true })).toBeVisible();
  const sourceSeat = page.locator('[data-play-seat="seat:1"]');
  const flipperSeat = page.locator('[data-play-seat="seat:2"]');
  await expect(panel).toContainText('Seat 3');
  await expect(sourceSeat).toHaveAttribute('data-lit', 'true');
  await expect(flipperSeat).not.toHaveAttribute('data-lit', 'true');
  if (shots && info.project.name === 'chromium') await page.screenshot({ path: `${shots}/live-seat.png` });

  // A visible source leaving play lights the flipper.
  await seat.click();
  publish([1, 2], (next) => {
    next.view.objects = next.view.objects.filter((object) => object.handle !== handle);
    for (const flip of next.view.random_outcomes ?? []) flip.source.gone = true;
  });
  await expect(panel.getByText('called tails', { exact: true })).toBeVisible();
  await expect(flipperSeat).toHaveAttribute('data-lit', 'true');
  await expect(sourceSeat).not.toHaveAttribute('data-lit', 'true');
  await page.clock.fastForward(6500);
  await expect(panel).toHaveCount(0, { timeout: 6500 });

  // A new human prompt expires the notice but leaves its toss time intact.
  const toss = page.locator('[data-play-table] canvas[data-toss]');
  publish([1, 2, 3]);
  await expect(toss).toHaveCount(1);
  publish([1, 2, 3], (next) => {
    // In Main 1, a Standard stop: priority waits for the player.
    next.view.turn.step = 'precombat_main';
    next.decision = {
      player: 0, token: 'v0-d1', reason: { reason: 'priority' },
      candidates: [{ candidate: 'action', action: { action: 'pass' } }],
      shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0], min: 1, max: 1, repeat: false }], rules: [] },
    };
    // A decision is read only with its engine-authored words (#1207).
    next.decision_context = { name: 'Priority', prompt: 'Pass priority?', submit: 'Pass', candidates: [{ text: 'pass' }] };
  });
  await expect(page.getByRole('button', { name: 'Pass', exact: true })).toBeVisible();
  await expect(toss).toHaveCount(1);
  await expect(page.getByRole('status').filter({ hasText: 'Mana Crypt, Seat 2, Tails, called heads, Lost' })).toHaveCount(1);
  await page.clock.fastForward(2000);
  await expect(panel).toHaveCount(0, { timeout: 2000 });

  // A die uses the same notice and the published natural result.
  await page.emulateMedia({ reducedMotion: 'reduce' });
  publish([1, 2, 3], next => {
    next.view.random_outcomes!.push({ kind: 'dice', id: 4, player: 0, turn: view.turn.number,
      source: { kind: 'effect' }, dice: [{ sides: 20, natural: 14 }] });
  });
  await expect(page.getByRole('region', { name: 'Die roll' })).toContainText('14');
  if (shots && info.project.name === 'chromium') await page.screenshot({ path: `${shots}/live-die.png` });
  await page.clock.fastForward(5000);
  await expect(page.getByRole('region', { name: 'Die roll' })).toHaveCount(0);
  await expect(toss).toBeVisible();
  await page.getByRole('button', { name: 'Clear dice' }).click();
  await expect(toss).toHaveCount(0);

  // A payment that comes with a flip shows the viewer's board at once, with no
  // notice over it, and focus held in the notice goes to the table; once paid, the board viewed before comes back.
  await expect(seat).toHaveAttribute('aria-pressed', 'true');
  publish([1, 2, 3, 5]);
  await panel.focus();
  publish([1, 2, 3, 5], (next) => {
    next.decision = { player: 0, token: 'v0-d2', reason: { reason: 'spend_mana', source: null }, candidates: [],
      shape: { shape: 'pay', cost: { generic: '1', colored: [] }, pool: [{ key: 'C', color: 'C', amount: '1' }], step: { step: 'spend', forced: null } } };
    next.decision_context = { name: 'Payment', prompt: 'Pay {1}', submit: 'Pay', candidates: [] };
  });
  await expect(seat).toHaveAttribute('aria-pressed', 'false');
  await expect(page.getByRole('status').filter({ hasText: 'Mana Crypt, Seat 2, Tails, called heads, Lost' })).toHaveCount(1);
  await page.clock.fastForward(1000);
  await expect(panel).toHaveCount(0, { timeout: 1000 });
  await expect(page.getByRole('region', { name: 'Live table', exact: true })).toBeFocused();
  publish([1, 2, 3, 5]);
  await expect(seat).toHaveAttribute('aria-pressed', 'true');

  // A revealed card can be pointed at, and its notice waits meanwhile.
  publish([1, 2, 3, 5], undefined, [{ kind: 'revealed', player: 1, from: { zone: 'hand', owner: 1 }, cards: [card.oracle_id], source: null, looked: false }]);
  const revealed = page.getByRole('region', { name: /revealed/ });
  await revealed.getByRole('button', { name: card.name }).hover();
  await page.clock.fastForward(6000);
  await expect(revealed).toBeVisible();
});
