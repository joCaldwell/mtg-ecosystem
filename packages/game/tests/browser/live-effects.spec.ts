import { type Page, type TestInfo } from '@playwright/test';
import { expect, freshTest, gotoJoin, test } from './shared-page.ts';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { PRESENTATION_PRODUCER_SHA256, PRESENTATION_SCHEMA_SHA256 } from '../../node_modules/@multiverse/game-server-sdk/generated/presentation-identity.ts';
import opening from '../current-opening.ts';
import type { SeatResume } from '@multiverse/game-server-sdk';

// Synthetic ongoing effects over the permitted opening capture, with two
// commanders and a land moved onto the battlefield. Proves display and
// lighting only, never that core would create these effects.
test.use({ trace: 'off', screenshot: 'off', video: 'off' });
const catalog = JSON.parse(readFileSync(new URL('../../../game-engine/tests/fixtures/expected-match-ir.json', import.meta.url), 'utf8'));
const deck = { commanders: [catalog.definitions[0].oracle_id], cards: [{ oracle_id: catalog.definitions[0].oracle_id, count: 99 }] };
const identity = { protocol_version: 2, match_id: opening.resume.match_id, engine_build_id: opening.resume.engine_build_id, server_build_id: opening.resume.server_build_id, catalog_sha256: opening.resume.catalog_sha256 };
// The producer's exact metadata for this capture, so cards carry their names.
const presentation = readFileSync(new URL('../../fixtures/foundations-opening/presentation.json', import.meta.url));
const presentationSha = createHash('sha256').update(presentation).digest('hex');
// EFFECTS_SHOTS=<dir> saves review screenshots.
const shots = process.env.EFFECTS_SHOTS;
// Settles transitions and art before each review shot.
const shoot = async (page: Page, info: TestInfo, name: string) => { if (shots && info.project.name === 'chromium') { await page.waitForTimeout(400); await page.screenshot({ path: `${shots}/${name}.png` }); } };

async function host(page: Page, effects = true, edit?: (view: Extract<SeatResume['state'], { status: 'available' }>['observation']['view']) => void) {
  const read = structuredClone(opening.resume) as SeatResume;
  if (read.state.status !== 'available') throw Error('fixture');
  const view = read.state.observation.view;
  view.setup = null;
  // A discard asks from the row above the hand, so the row has a place to measure.
  const discard = view.objects.find((object) => object.zone.zone === 'hand' && object.owner === 0)!.handle;
  read.state.observation.decision = { player: 0, token: 'synthetic-effects', reason: { reason: 'discard' }, candidates: [{ candidate: 'object', object: discard }],
    shape: { shape: 'pick', slots: [{ role: { role: 'choice' }, subject: null, allowed: [0], min: 1, max: 1, repeat: false }], rules: [] } };
  read.state.observation.decision_context = { name: 'Discard', prompt: 'Discard a card', candidates: [{ text: 'Discard' }] };
  view.turn.step = 'precombat_main';
  const mine = 'v0-o0', theirs = 'v0-o8', land = 'v0-o1';
  for (const object of view.objects) if ([mine, theirs, land].includes(object.handle)) object.zone = { zone: 'battlefield' };
  view.players[0]!.hand_count -= 1;
  const by = (handle: string) => {
    const object = view.objects.find((o) => o.handle === handle)!;
    return { source: { announced: handle, current: handle }, oracle_id: object.oracle_id, controller: object.controller };
  };
  const now = view.turn.number;
  view.effects = [
    { kind: 'continuous', handle: 'fx-pump', origin: by(theirs), text: '+2/+2, gains flying', affects: 'Isamaru, Hound of Konda', cards: [mine],
      duration: { duration: 'end_of_turn', turn: now }, mark: { icon: 'up', tone: 'good' } },
    { kind: 'other', handle: 'fx-unpreventable', origin: by(theirs), text: 'Damage can’t be prevented', affects: 'everyone', table: true,
      duration: { duration: 'end_of_turn', turn: now }, mark: { icon: 'bolt', tone: 'bad' } },
    { kind: 'prevent_damage', handle: 'fx-fog', origin: by(land), text: 'Prevent all combat damage', affects: 'everyone', table: true,
      duration: { duration: 'end_of_combat', turn: now }, mark: { icon: 'shield', tone: 'good' } },
    { kind: 'other', handle: 'fx-pacify', origin: by(mine), text: 'Can’t block', affects: 'Yargle and Multani', cards: [theirs],
      duration: { duration: 'until_turn_of', player: 0 }, mark: { icon: 'ban', tone: 'bad' } },
    { kind: 'other', handle: 'fx-shield', origin: by(land), text: 'Regeneration shield', affects: 'Isamaru, Hound of Konda', cards: [mine],
      duration: { duration: 'as_long_as', pending: false, condition: 'Plains is untapped' }, mark: { icon: 'shield', tone: 'accent' } },
    { kind: 'player_rule', handle: 'fx-life', origin: by(mine), text: 'Can’t gain life', affects: 'Seat 2, Seat 3, Seat 4', players: [1, 2, 3],
      duration: { duration: 'indefinite' }, mark: { icon: 'nolife', tone: 'bad' }, player_rule: { does: 'can’t gain life', solo_capital: true } },
  ];
  if (!effects) view.effects = [];
  edit?.(view);
  await page.route('**/client-config.json', route => route.fulfill({ json: { client_config_version: 1, server_origin: 'http://127.0.0.1:18741' } }));
  await page.route(`**/presentation/${presentationSha}.json`, route => route.fulfill({ body: presentation, contentType: 'application/json' }));
  await page.route('**/v1/**', async route => {
    const incoming = route.request(), path = new URL(incoming.url()).pathname;
    if (path.endsWith('/manifest')) { await route.fulfill({ json: { ...identity, profile: opening.profile, decks: [deck, deck, deck, deck], starting_player: 0 } }); return; }
    if (path.endsWith('/presentation')) {
      await route.fulfill({ json: { catalog_sha256: read.catalog_sha256, path: `/presentation/${presentationSha}.json`, presentation_schema_sha256: PRESENTATION_SCHEMA_SHA256,
        presentation_sha256: presentationSha, presentation_version: 1, producer_sha256: PRESENTATION_PRODUCER_SHA256 } }); return;
    }
    if (path.endsWith('/resume')) { await route.fulfill({ json: read }); return; }
    // No stream updates occur in these static-effect tests; hold the long poll
    // open until page close so the client never spins on 100ms empty polls.
    if (path.endsWith('/events')) { await new Promise<void>(resolve => { page.once('close', () => resolve()); }); return; }
    await route.fulfill({ status: 404, json: {} });
  });
  await gotoJoin(page);
  await page.getByLabel('Single-seat bootstrap file').setInputFiles({ name: 'synthetic-seat.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify({ ...identity, bootstrap_version: 1, server_origin: 'http://127.0.0.1:18741', viewer: 0, capability: 'a'.repeat(64) })) });
  await expect(page.getByRole('heading', { name: 'Connected, Seat 1', exact: true })).toBeVisible();
  await page.getByRole('link', { name: 'Open live table' }).click();
}

test('the Effects tab groups ongoing effects, lights what each touches and shows its board', async ({ page }, info) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await host(page);
  const toggle = page.getByRole('button', { name: 'Effects: 6', exact: true });
  // The panel starts open, named by its control.
  await expect(toggle).toHaveAttribute('aria-expanded', 'true');
  const panel = page.locator(`[id="${await toggle.getAttribute('aria-controls')}"]`);
  await expect(panel).toHaveAttribute('aria-label', 'Effects');
  // A permanent holding an effect on another while something lasts names what it holds.
  await page.locator('[data-play-card][data-play-id="v0-o1"]').hover();
  await expect(page.locator('[data-play-popup][aria-hidden="true"]')).toContainText('Regeneration shield → Isamaru, Hound of Konda');
  await page.mouse.move(2, 2);
  const pump = page.locator('[data-effect-id="fx-pump"]');
  await expect(pump).toContainText('+2/+2, gains flying');
  await expect(pump).toContainText('Yargle and Multani');
  await pump.getByText('Isamaru, Hound of Konda', { exact: true }).hover();
  await expect(page.locator('[data-play-popup][aria-hidden="true"]')).toContainText('Isamaru, Hound of Konda');
  await expect(page.locator('[data-effect-id="fx-unpreventable"]')).toContainText('Damage can’t be prevented');
  await expect(page.locator('[data-effect-id="fx-pacify"]')).toContainText('Can’t block');
  await expect(page.locator('[data-effect-id="fx-life"]')).toContainText('Can’t gain life → Seat 2, Seat 3, Seat 4');
  // A group folds under its row and opens again.
  const combat = page.getByRole('button', { name: /^This combat/ });
  await combat.click();
  await expect(combat).toHaveAttribute('aria-expanded', 'false');
  await expect(page.locator(`[id="${await combat.getAttribute('aria-controls')}"]`)).toBeHidden();
  await combat.click();
  await expect(combat).toHaveAttribute('aria-expanded', 'true');
  await shoot(page, info, 'effects-tab');

  // Hover lights the target on this board and the source's seat chip.
  await pump.hover();
  const isamaru = page.locator('[data-play-card][data-lit]');
  await expect(isamaru).toHaveCount(1);
  await expect(page.locator('[data-play-seat="seat:1"][data-lit]')).toHaveCount(1);
  await shoot(page, info, 'effects-tab-hovered');

  // Clicking an effect whose card is on another board shows that board.
  const pacify = page.locator('[data-effect-id="fx-pacify"]');
  await pacify.locator('[data-card-reference]').first().click();
  await expect(pacify.locator(':focus')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Show Seat 2\'s board' })).toHaveAttribute('aria-pressed', 'true');

  // Leaving the list clears the lighting.
  await page.mouse.move(0, 0);
  await expect(page.locator('[data-play-card][data-lit]')).toHaveCount(0);
  await toggle.click();
  await expect(toggle).toHaveAttribute('aria-expanded', 'false');
  await expect(panel).toHaveCount(0);
});
test('a card attached to a player marks and lights that player, from the card and from its Effects line', async ({ page }, info) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await host(page, false, (view) => {
    view.objects.find((o) => o.handle === 'v0-o1')!.attached_player = 2;
    view.objects.find((o) => o.handle === 'v0-o8')!.attached_player = 0;
  });
  await expect(page.locator('[data-effect-id="attached:v0-o8"]')).toContainText('Seat 2');
  const plains = page.locator('[data-play-card][data-play-id="v0-o1"]'), lit = page.locator('[data-play-seat][data-lit]');
  await expect(page.locator('[data-play-slot]', { has: plains }).locator('[data-attached]')).toHaveText('3');
  await plains.hover();
  await expect(lit).toHaveAttribute('data-play-seat', 'seat:2');
  await shoot(page, info, 'attached-card-hovered');
  const preview = page.locator('[data-play-popup][aria-hidden="true"]');
  await expect(preview).toContainText('Attached to Seat 3');
  await expect(preview).not.toContainText('while attached');
  const line = page.locator('[data-effect-id="attached:v0-o1"]');
  await expect(line).toContainText('Attached → Seat 3');
  await line.hover();
  await expect(plains).toHaveAttribute('data-lit', 'source');
  await expect(lit).toHaveAttribute('data-play-seat', 'seat:2');
  await shoot(page, info, 'attached-effect-hovered');
});
test('a cursed player\'s standing mark counts the Curses, and a tap lists them', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 768 });
  await host(page, false, (view) => {
    for (const o of view.objects) if (o.handle === 'v0-o1' || o.handle === 'v0-o8') Object.assign(o, { attached_player: 1, characteristics: { ...o.characteristics, subtypes: ['Aura', 'Curse'] } });
  });
  await page.getByRole('button', { name: 'Seat 2: 2 Curses', exact: true }).click();
  const list = page.getByRole('dialog', { name: 'Seat 2: 2 Curses', exact: true });
  await expect(list.getByRole('button', { name: 'Plains', exact: false })).toBeVisible();
  await expect(list.getByRole('button', { name: 'Yargle and Multani', exact: false })).toBeVisible();
});
test('an effect on a card in a closed pile lights that pile, or the chip of the seat it belongs to', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await host(page, true, (view) => {
    for (const o of view.objects) if (o.handle === 'v0-o0' || o.handle === 'v0-o8') { o.zone = { zone: 'graveyard', owner: o.owner }; view.players[o.owner]!.graveyard.push(o.handle); }
  });
  await page.locator('[data-effect-id="fx-pump"]').hover();
  await expect(page.locator('[data-play-pile$="graveyard"] [data-lit]')).toHaveAttribute('data-lit', 'target');
  await expect(page.locator('[data-play-seat][data-lit]')).toHaveAttribute('data-play-seat', 'seat:1');
});
test('a player\'s keywords are one mark that names them and opens their list', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 768 });
  await host(page, true, (view) => Object.assign(view.players[1]!, { keywords: ['protection_from_everything'] }));
  await page.getByRole('button', { name: 'Seat 2: Protection from everything', exact: true }).click();
  await expect(page.getByRole('dialog').getByText('Protection from everything', { exact: true })).toBeVisible();
});
freshTest('a card that comes under a still pointer opens no preview until the pointer moves', async ({ page }) => {
  await page.clock.install();
  await host(page, true);
  const preview = page.locator('[data-play-popup][aria-hidden="true"]'), box = (await page.locator('[data-play-card][data-play-id="v0-o0"]').boundingBox())!;
  // A layer over the table stands for the bar that closes, or the card that slides in.
  const layer = await page.evaluateHandle(() => { const over = document.createElement('div'); over.style.cssText = 'position:fixed;inset:0;z-index:9999'; return document.body.appendChild(over); });
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await layer.evaluate((over) => over.remove());
  await page.clock.fastForward(700);
  await expect(preview).toHaveCount(0);
  await page.mouse.move(box.x + box.width / 2 + 9, box.y + box.height / 2);
  await expect(preview).toBeVisible();
});
test('a preview too tall for the window keeps its effects on screen and each source once', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 768 });
  await host(page, true, (view) => {
    const pump = view.effects![0]!, sources = view.objects.filter((o) => ['v0-o0', 'v0-o1', 'v0-o8'].includes(o.handle));
    view.objects.find((o) => o.handle === 'v0-o0')!.attachments = ['v0-o1'];
    view.objects.find((o) => o.handle === 'v0-o1')!.attached_to = 'v0-o0';
    view.effects = sources.flatMap((o) => [0, 1].map((n) => ({ ...pump, handle: `fx-${o.handle}-${n}`, origin: { source: { announced: o.handle, current: o.handle }, oracle_id: o.oracle_id!, controller: 0 } })));
  });
  await page.locator('[data-play-card][data-play-id="v0-o0"]').hover();
  const preview = page.locator('[data-play-popup][aria-hidden="true"]'), lines = preview.locator('[data-play-preview-lines]');
  await expect(lines.getByRole('list', { name: 'Effects', includeHidden: true }).getByRole('listitem', { includeHidden: true })).toHaveCount(3);
  const told = (await lines.boundingBox())!;
  for (const box of [(await preview.boundingBox())!, told]) expect(box.x >= 0 && box.y >= 0 && box.x + box.width <= 1024 && box.y + box.height <= 768).toBe(true);
  // Pointing at the attached card's chip shows that card.
  await lines.getByText('Plains', { exact: true }).hover();
  await expect(preview.locator('[data-face-name]')).toHaveText('Plains');
});
test('effect marks are off until turned on, then mark cards and players with a tip', async ({ page }, info) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await host(page);
  await expect(page.locator('[data-effect-mark]')).toHaveCount(0);
  await shoot(page, info, 'marks-off');

  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const toggle = page.getByRole('menuitemcheckbox', { name: 'Effect marks on cards and life', exact: true });
  await expect(toggle).toHaveAttribute('aria-checked', 'false');
  await toggle.click();
  await expect(toggle).toHaveAttribute('aria-checked', 'true');
  await page.keyboard.press('Escape');
  // Isamaru: a raise and a regeneration shield; the other seats: no life gain.
  const isamaru = page.locator('[data-play-slot]').filter({ has: page.locator('[data-play-card]', { hasText: /Isamaru/ }) }).first();
  await expect(isamaru.locator('[data-effect-mark]')).toHaveCount(2);
  for (const seat of ['seat:1', 'seat:2', 'seat:3']) await expect(page.locator(`[data-play-seat="${seat}"] [data-effect-mark="fx-life"]`)).toHaveCount(1);
  await expect(page.locator('[data-play-seat="seat:0"] [data-effect-mark]')).toHaveCount(0);
  // Table-wide effects have no mark: the Effects panel lists them.
  await expect(page.locator('[data-effect-mark="fx-unpreventable"], [data-effect-mark="fx-fog"]')).toHaveCount(0);
  await expect(page.locator('[data-effect-id="fx-unpreventable"]')).toBeVisible();
  await shoot(page, info, 'marks-on');
  // The prompt covers no card, on the board or in the hand.
  await expect.poll(() => page.evaluate(() => {
    const prompt = document.querySelector('[data-play-prompt] [data-play-keep]')!.getBoundingClientRect();
    return [...document.querySelectorAll('[data-play-card]')].map((card) => card.getBoundingClientRect())
      .filter((box) => box.top < prompt.bottom && box.bottom > prompt.top && box.left < prompt.right && box.right > prompt.left).length;
  })).toBe(0);

  await isamaru.locator('[data-effect-mark="fx-pump"]').hover();
  const tip = page.getByRole('tooltip');
  await expect(tip).toContainText('Yargle and Multani');
  await expect(tip).toContainText('+2/+2, gains flying');
  await expect(tip).toContainText('This turn');
  await page.mouse.move(0, 0);
  await expect(tip).toHaveCount(0);

  // Every mark takes focus and shows its tip while focused.
  await page.locator('[data-play-seat="seat:1"] [data-effect-mark="fx-life"]').focus();
  await expect(tip).toContainText('Can’t gain life');
  await page.locator('[data-play-seat="seat:1"] [data-effect-mark="fx-life"]').blur();
  await expect(tip).toHaveCount(0);

  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await toggle.click();
  await expect(page.locator('[data-effect-mark]')).toHaveCount(0);
});
test('across desktop viewports no card on the board or in the hand is cut off', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await host(page);
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('menuitemcheckbox', { name: 'Effect marks on cards and life', exact: true }).click();
  await page.keyboard.press('Escape');
  await page.mouse.move(0, 0);
  for (const [width, height] of [[1280, 800], [1440, 900], [1920, 1080]] as const) {
    await page.setViewportSize({ width, height });
    // Measured in one pass, retried while layout reflows.
    await expect.poll(() => page.evaluate(() => {
      const box = (selector: string) => document.querySelector(selector)!.getBoundingClientRect();
      const within = (inner: DOMRect, outer: DOMRect) => inner.top >= outer.top - .5 && inner.bottom <= outer.bottom + .5
        && inner.left >= outer.left - .5 && inner.right <= outer.right + .5;
      const field = box('[data-play-field]'), table = box('[data-play-table]');
      const board = [...document.querySelectorAll('[data-play-field] [data-play-card]')].map((card) => card.getBoundingClientRect());
      const hand = [...document.querySelectorAll('[data-play-hand] [data-play-card]')].map((card) => card.getBoundingClientRect());
      return { board: board.every((card) => within(card, field)), hand: hand.length > 0 && hand.every((card) => within(card, table)) };
    })).toEqual({ board: true, hand: true });
  }
});
