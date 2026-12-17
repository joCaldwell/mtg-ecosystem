import { expect, test, type Page, type TestInfo } from '@playwright/test';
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
    { effect: 'continuous', handle: 'fx-pump', origin: by(theirs), targets: [{ announced: mine, current: mine }],
      changes: [{ change: 'power_toughness', deltas: [{ power: '2', toughness: '2' }] }, { change: 'add_keywords', keywords: ['flying'] }],
      duration: { duration: 'end_of_turn', turn: now } },
    { effect: 'damage_cant_be_prevented', handle: 'fx-unpreventable', origin: by(theirs), kind: 'all', duration: { duration: 'end_of_turn', turn: now } },
    { effect: 'prevent_damage', handle: 'fx-fog', origin: by(land), kind: 'combat', duration: { duration: 'end_of_combat', turn: now } },
    { effect: 'combat_prohibition', handle: 'fx-pacify', origin: by(mine), affects: { scope: 'target', target: { announced: theirs, current: theirs } },
      restriction: 'cant_block', duration: { duration: 'until_turn_of', player: 0 } },
    { effect: 'regeneration_shield', handle: 'fx-shield', origin: by(land), target: { announced: mine, current: mine },
      duration: { duration: 'as_long_as', pending: false, cond: { cond: 'satisfies', object: { ref: 'source' }, filter: [{ atom: 'untapped' }] } } },
    { effect: 'player_restriction', handle: 'fx-life', origin: by(mine), players: [1, 2, 3], action: 'gain_life', duration: { duration: 'indefinite' } },
  ];
  if (!effects) view.effects = [];
  edit?.(view);
  await page.route('**/client-config.json', route => route.fulfill({ json: { client_config_version: 1, server_origin: 'http://127.0.0.1:18741' } }));
  await page.route(`**/presentation/${presentationSha}.json`, route => route.fulfill({ body: presentation, contentType: 'application/json' }));
  await page.route('**/v1/**', async route => {
    const incoming = route.request(), path = new URL(incoming.url()).pathname;
    if (path.endsWith('/manifest')) { await route.fulfill({ json: { ...identity, profile: opening.profile, decks: [deck, deck, deck, deck], starting_player: 0, catalog } }); return; }
    if (path.endsWith('/presentation')) {
      await route.fulfill({ json: { catalog_sha256: read.catalog_sha256, path: `/presentation/${presentationSha}.json`, presentation_schema_sha256: PRESENTATION_SCHEMA_SHA256,
        presentation_sha256: presentationSha, presentation_version: 1, producer_sha256: PRESENTATION_PRODUCER_SHA256 } }); return;
    }
    if (path.endsWith('/resume')) { await route.fulfill({ json: read }); return; }
    if (path.endsWith('/events')) { await route.fulfill({ json: { protocol_version: 2, entries: [], next: new URL(incoming.url()).searchParams.get('after') ?? read.next, has_more: false } }); return; }
    await route.fulfill({ status: 404, json: {} });
  });
  await page.goto('/join');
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
  // A row per group, its count beside it; each folds.
  const groups = ['This turn', 'This combat', 'Until your next turn', 'While Plains is untapped', 'For the rest of the game'];
  await expect(page.getByRole('heading', { level: 3 })).toHaveText(groups.map((group) => new RegExp(`^${group}\\d+ effects?$`)));
  const pump = page.locator('[data-effect-id="fx-pump"]');
  await expect(pump).toContainText('+2/+2, gains flying');
  await expect(pump).toContainText('Yargle and Multani → Isamaru, Hound of Konda');
  await expect(page.locator('[data-effect-id="fx-unpreventable"]')).toContainText('Damage can’t be prevented');
  await expect(page.locator('[data-effect-id="fx-pacify"]')).toContainText('Can’t block');
  await expect(page.locator('[data-effect-id="fx-life"]')).toContainText('Can’t gain life Isamaru, Hound of Konda → Seat 2, Seat 3, Seat 4');
  // Other players' names take their seat's colour.
  await expect(page.locator('[data-effect-id="fx-life"] span[style*="--game-panel-seat"]')).toHaveText(['Seat 2', 'Seat 3', 'Seat 4']);
  // A group folds under its row and opens again.
  const combat = page.getByRole('button', { name: /^This combat/ });
  await combat.click();
  await expect(combat).toHaveAttribute('aria-expanded', 'false');
  await expect(page.locator(`[id="${await combat.getAttribute('aria-controls')}"]`)).toBeHidden();
  await combat.click();
  await expect(combat).toHaveAttribute('aria-expanded', 'true');
  await shoot(page, info, 'effects-tab');

  // Hover lights the target on this board and the source's seat chip; the rest dims.
  await pump.hover();
  const isamaru = page.locator('[data-play-card][data-lit]');
  await expect(isamaru).toHaveCount(1);
  await expect(page.locator('[data-play-seat="seat:1"][data-lit]')).toHaveCount(1);
  await expect(page.locator('[data-play-card]:not([data-lit])').first()).toHaveCSS('opacity', '0.28');
  await shoot(page, info, 'effects-tab-hovered');

  // Clicking an effect whose card is on another board shows that board.
  await page.locator('[data-effect-id="fx-pacify"]').click();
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
  await host(page, false, (view) => { view.objects.find((o) => o.handle === 'v0-o1')!.attached_player = 2; });
  const plains = page.locator('[data-play-card][data-play-id="v0-o1"]'), lit = page.locator('[data-play-seat][data-lit]');
  await expect(page.locator('[data-play-slot]', { has: plains }).locator('[data-attached]')).toHaveText('3');
  await plains.hover();
  await expect(lit).toHaveAttribute('data-play-seat', 'seat:2');
  await shoot(page, info, 'attached-card-hovered');
  const line = page.locator('[data-effect-id="attached:v0-o1"]');
  await expect(line).toContainText('Attached Plains → Seat 3');
  await line.hover();
  await expect(plains).toHaveAttribute('data-lit', 'source');
  await expect(lit).toHaveAttribute('data-play-seat', 'seat:2');
  await shoot(page, info, 'attached-effect-hovered');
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
test('a keyword coming or going moves nothing on a seat, and its mark names it', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 768 });
  const places: unknown[] = [];
  for (const keywords of [[], ['protection_from_everything']]) {
    await host(page, true, (view) => { for (const p of view.players) Object.assign(p, { keywords }); });
    const seat = page.locator('[data-play-seat="seat:1"]');
    await expect(seat.locator('[data-play-keywords]')).toHaveCount(keywords.length);
    places.push(await seat.evaluate((e) => [...e.querySelectorAll('*')].filter((x) => !x.closest('[data-play-keywords]')).map((x) => { const b = x.getBoundingClientRect(); return [x.tagName, b.x, b.y, b.width, b.height]; })));
  }
  expect(places[1]).toEqual(places[0]);
  await expect(page.getByRole('button', { name: 'Seat 2: Protection from everything', exact: true })).toBeVisible();
});
test('a preview too tall for the window tells its effects beside the face, each source once, and holds still', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 768 });
  await host(page, true, (view) => {
    const pump = view.effects![0]!, sources = view.objects.filter((o) => ['v0-o0', 'v0-o1', 'v0-o8'].includes(o.handle));
    view.objects.find((o) => o.handle === 'v0-o0')!.attachments = ['v0-o1'];
    view.objects.find((o) => o.handle === 'v0-o1')!.attached_to = 'v0-o0';
    view.effects = sources.flatMap((o) => [0, 1].map((n) => ({ ...pump, handle: `fx-${o.handle}-${n}`, origin: { source: { announced: o.handle, current: o.handle }, oracle_id: o.oracle_id!, controller: 0 } })));
  });
  await page.locator('[data-play-card][data-play-id="v0-o0"]').hover();
  const preview = page.locator('[data-play-popup][aria-hidden="true"]'), lines = preview.locator('[data-play-preview-lines]');
  await expect(lines.getByRole('list', { name: 'Effects', includeHidden: true }).locator('> li')).toHaveCount(3);
  const face = (await lines.locator('..').boundingBox())!, told = (await lines.boundingBox())!;
  for (const box of [face, told]) expect(box.x >= 0 && box.y >= 0 && box.x + box.width <= 1024 && box.y + box.height <= 768).toBe(true);
  expect(told.x + told.width).toBeLessThan(face.x);
  // Pointing at the attached card's chip shows that card without moving the chip away.
  await lines.getByText('Plains', { exact: true }).hover();
  await expect(preview.locator('[data-face-name]')).toHaveText('Plains');
  const still = (await lines.boundingBox())!;
  for (const side of ['x', 'y', 'width', 'height'] as const) expect(still[side]).toBeCloseTo(told[side], 0);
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
  // The prompt has a row of its own: it covers no card, on the board or in the hand.
  await expect.poll(() => page.evaluate(() => {
    const prompt = document.querySelector('[data-play-prompt] section')!.getBoundingClientRect();
    const field = document.querySelector('[data-play-field]')!.getBoundingClientRect();
    const covered = [...document.querySelectorAll('[data-play-card]')].map((card) => card.getBoundingClientRect())
      .filter((box) => box.top < prompt.bottom && box.bottom > prompt.top && box.left < prompt.right && box.right > prompt.left).length;
    return { below: prompt.top >= field.bottom, covered };
  })).toEqual({ below: true, covered: 0 });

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
for (const [width, height] of [[1280, 800], [1440, 900], [1920, 1080]] as const) {
  test(`at ${width}×${height} the board, prompt and hand share the table without overlap`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await host(page);
    await page.getByRole('button', { name: 'Settings', exact: true }).click();
    await page.getByRole('menuitemcheckbox', { name: 'Effect marks on cards and life', exact: true }).click();
    await page.keyboard.press('Escape');
    await page.mouse.move(0, 0);
    // Measured in one pass, retried while the drawer's slide-in reflows the table.
    await expect.poll(() => page.evaluate(() => {
      const box = (selector: string) => document.querySelector(selector)!.getBoundingClientRect();
      const within = (inner: DOMRect, outer: DOMRect) => inner.top >= outer.top - .5 && inner.bottom <= outer.bottom + .5
        && inner.left >= outer.left - .5 && inner.right <= outer.right + .5;
      const field = box('[data-play-field]'), prompt = box('[data-play-prompt]'), table = box('[data-play-table]');
      const board = [...document.querySelectorAll('[data-play-field] [data-play-card]')].map((card) => card.getBoundingClientRect());
      const hand = [...document.querySelectorAll('[data-play-hand] [data-play-card]')].map((card) => card.getBoundingClientRect());
      const count = document.querySelector('[data-play-hand] > [title$=" in hand"]')!.getBoundingClientRect();
      // The count straddles the last card's outer edge, centred on its lower half.
      const last = hand.reduce((a, b) => (b.right > a.right ? b : a), hand[0]!);
      const middle = (count.top + count.bottom) / 2;
      const anchored = count.left < last.right && count.right > last.right && middle > (last.top + last.bottom) / 2 && middle < last.bottom;
      // Bare like the playtester's, the drawer runs past the felt to .5rem above the table's foot.
      const drawer = box('aside[aria-label="Effects"]');
      return { board: board.every((card) => within(card, field)), prompt: prompt.top >= field.bottom,
        hand: hand.length > 0 && hand.every((card) => within(card, table)), count: within(count, table) && anchored, foot: Math.round(table.bottom - drawer.bottom) };
    })).toEqual({ board: true, prompt: true, hand: true, count: true, foot: 8 });
  });
}
