/** Browser contracts for live table priority, stops, combat, hand drag and stage decisions. */
import { type Locator, type Page } from '@playwright/test';
import { expect, test } from './shared-page.ts';
import { host, menuItem, settled } from './live-host.ts';

test.use({ trace: 'off', screenshot: 'off', video: 'off' });

const ownSteps = (page: Page) => page.getByRole('group', { name: 'Steps of your turn: dots are your stops' });

test('a room in the Effects panel is selected before Enter submits it', async ({ page }) => {
  const { commands } = await host(page, 'room');
  const panel = page.getByRole('region', { name: 'Dungeons' });
  await panel.getByRole('button', { name: /^Dark Pool/ }).click();
  await page.getByRole('button', { name: 'Log', exact: true }).click();
  await expect(panel).toBeHidden();
  await page.getByRole('button', { name: /^Effects:/ }).click();
  await expect(panel.getByRole('button', { name: /^Dark Pool/ })).toHaveAttribute('aria-pressed', 'true');
  expect(commands).toHaveLength(0);
  await page.getByRole('button', { name: /^Enter Dark Pool/ }).click();
  await expect.poll(() => commands).toEqual([{ answer: 'pick', picks: [[1]] }]);
});

test('any card can be named', async ({ page }) => {
  const { commands } = await host(page, 'name');
  const found = (text: string) => text === 'tower' ? { names: [], total: 0, misfit: 'Command Tower is a land' } : { names: [{ name: 'Oblivion Stone', image_url: null }], total: 1 };
  await page.route('**/card-names', async (route) => {
    const { text } = route.request().postDataJSON() as { text: string };
    await route.fulfill({ json: { protocol_version: 2, found: found(text) } });
  });
  const bar = page.getByRole('region', { name: 'Test', exact: true }), field = page.getByRole('searchbox', { name: 'Type a card name' });
  await expect(page.getByRole('button', { name: 'View table' })).toHaveCount(1);
  await expect(page.getByLabel('Name Seen Card')).toBeVisible();
  await expect(bar.getByRole('button', { name: /^Pay/ })).toBeDisabled();
  await field.fill('tower');
  await expect(page.getByText('Command Tower is a land')).toBeVisible();
  await field.fill('oblivion');
  await field.press('Space');
  await page.getByLabel('Name Oblivion Stone').click();
  expect(commands).toHaveLength(0);
  await page.keyboard.press('Enter');
  await expect.poll(() => JSON.stringify(commands)).toContain('"answer":"name","name":"Oblivion Stone"');
});

test('the concede dialog closes once the seat is out, though the host has not yet reported the concession', async ({ page }) => {
  const proof = await host(page, 'priority', { leaves: true });
  proof.release();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await menuItem(page, 'Concede…').click();
  await page.getByRole('dialog', { name: 'Concede this game?' }).getByRole('button', { name: 'Concede', exact: true }).click();
  await expect(page.getByRole('dialog', { name: 'Concede this game?' })).toHaveCount(0);
  expect(proof.commands).toEqual([{ kind: 'concede' }]);
});

test('live supplied discard submits its original context and journals exact bytes before sending', async ({ page }) => {
  const proof = await host(page, 'discard');
  const lit = page.getByRole('button', { name: /^Choosable: Discard\b/ });
  await expect(lit).toHaveCount(1);
  await expect(page.getByRole('button', { name: 'Discard none', exact: true })).toBeEnabled();
  await expect(page.getByRole('button', { name: 'Discard', exact: true })).toHaveCount(0);
  await lit.click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({ answer: 'pick', picks: [[0]] });
});

test('passing asks about usable floating mana: Escape keeps priority, Space passes', async ({ page }) => {
  const proof = await host(page, 'priority', { floating: true });
  const dialog = page.getByRole('dialog');
  await page.getByRole('button', { name: 'Pass', exact: true }).click();
  await expect(dialog).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog).toHaveCount(0);
  expect(proof.commands).toEqual([]);
  await page.getByRole('button', { name: 'Pass', exact: true }).click();
  await expect(dialog).toBeVisible();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[0]] }]);
});

test('at priority a graveyard cast puts up no bar, payable or not, and is cast from its pile', async ({ page }) => {
  const proof = await host(page, 'priority', { yard: true });
  await expect(page.getByRole('button', { name: 'Pass', exact: true })).toBeVisible();
  await expect(page.getByText('Act or pass priority')).toHaveCount(0);
  const pass = page.getByRole('button', { name: 'Pass', exact: true });
  await expect(pass).toHaveAttribute('aria-keyshortcuts', 'Space');
  await page.locator('[data-play-hand] [data-play-card][data-candidate]').click();
  const choice = page.getByRole('button', { name: 'play_land', exact: true });
  await expect(choice).toBeVisible();
  await expect(pass).not.toHaveAttribute('aria-keyshortcuts', 'Space');
  await page.locator('[data-play-table]').focus();
  await page.keyboard.press('Space');
  await page.waitForTimeout(200);
  expect(proof.commands).toEqual([]);
  await page.getByRole('button', { name: 'Back', exact: true }).click();
  await expect(choice).toHaveCount(0);
  // With another board shown, the player's own chip counts none of what they may only do.
  await page.getByRole('button', { name: "Show Seat 2's board", exact: true }).click();
  const home = page.getByRole('button', { name: 'Show your board', exact: true });
  await expect(home).toHaveAttribute('aria-pressed', 'false');
  await expect(page.getByRole('button', { name: /to choose on your board/ })).toHaveCount(0);
  await home.click();
  const pile = page.getByRole('button', { name: /^Graveyard, 2 cards.*1 to choose\. Open$/ });
  await pile.press('Enter');
  await expect(pass).not.toHaveAttribute('aria-keyshortcuts', 'Space');
  await page.getByLabel('Graveyard', { exact: true }).locator('[data-play-card][data-candidate]').press('Enter');
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[1]] }]);
});

test('a yield answers only the offered priority pass, and cancelling it is one click', async ({ page }) => {
  const proof = await host(page, 'priority');
  const main = ownSteps(page).getByRole('button', { name: /^Main 1: stops on your turn\./ });
  await expect(main).toHaveAttribute('aria-current', 'step');
  await page.waitForTimeout(200);
  expect(proof.commands).toEqual([]);
  await expect(page.getByRole('button', { name: 'Pass', exact: true })).toHaveAttribute('aria-keyshortcuts', 'Space');
  await page.getByRole('button', { name: 'Pass until', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Pass until', exact: true })).not.toBeFocused();
  await page.keyboard.press('t');
  await expect.poll(() => proof.passed.length).toBe(1);
  expect(proof.commands).toEqual([]);
  await expect(page.getByText('Passing until end of turn', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Cancel: Passing until end of turn', exact: true }).click();
  await expect(page.getByText('Passing until end of turn', { exact: true })).toHaveCount(0);
});

test('A hand card drags by pointer: Esc cancels, a drop reorders the hand, the land drops onto the field before the host answers', async ({ page }) => {
  const proof = await host(page, 'land');
  const hand = page.getByRole('group', { name: /^Hand, / });
  const order = () => hand.locator('[data-play-slot]').evaluateAll((all) => all.map((e) => e.getAttribute('data-play-first')!));
  const drag = async (id: string, to: Locator, end: () => Promise<void>) => {
    const [from, at] = [(await hand.locator(`[data-play-id="${id}"][data-drag]`).boundingBox())!, (await to.boundingBox())!];
    await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
    await page.mouse.down();
    await page.mouse.move(at.x + at.width - 4, at.y + at.height / 2, { steps: 10 });
    await end();
  };
  await expect(hand.locator(`[data-play-id="${proof.handle}"][data-drag]`)).toBeVisible();
  await settled(page);
  const before = await order(), [moved] = before.filter((id) => id !== proof.handle);
  const held = (await hand.locator(`[data-play-id="${moved}"]`).boundingBox())!;
  await page.mouse.move(held.x + held.width / 2, held.y + held.height / 2);
  await page.mouse.down();
  for (const [up, gap] of [[12, 1], [300, 0], [12, 1]] as const) {
    await page.mouse.move(held.x + held.width / 2, held.y + held.height / 2 - up);
    await expect(hand.locator('[data-play-gap]')).toHaveCount(gap);
  }
  await page.keyboard.press('Escape');
  await page.mouse.up();
  await settled(page);
  await drag(moved!, hand.locator(`[data-play-id="${before.at(-1)}"]`), () => page.mouse.up());
  await expect.poll(order).toEqual([...before.filter((id) => id !== moved), moved]);
  await page.reload();
  await proof.join();
  await expect.poll(order).toEqual([...before.filter((id) => id !== moved), moved]);
  await settled(page);
  const field = page.locator('[data-play-field]').last();
  await drag(proof.handle, field, async () => { await page.keyboard.press('Escape'); await page.mouse.up(); });
  await settled(page);
  expect(proof.commands).toHaveLength(0);
  await drag(proof.handle, field, () => page.mouse.up());
  await page.keyboard.press('v');
  await expect(page.getByRole('button', { name: 'Switch to focused view (V)' })).toBeVisible();
  await expect.poll(() => proof.commands.length).toBe(1);
  await expect(page.getByRole('group', { name: 'Lands', exact: true }).locator(`[data-play-id="${proof.handle}"]`)).toBeVisible();
});

test('Space on the next priority while the last pass is unanswered is sent when the answer comes', async ({ page }) => {
  const proof = await host(page, 'priority', { late: true });
  await page.getByRole('region', { name: 'Live table', exact: true }).focus();
  await page.keyboard.press('Space');
  await expect(ownSteps(page).getByRole('button', { name: /^Main 2:/ })).toHaveAttribute('aria-current', 'step');
  await page.keyboard.press('Space');
  proof.release();
  await expect.poll(() => proof.commands.length).toBe(2);
});

test('editing both sides keeps the picker open and holds removals until the pause or next command', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const proof = await host(page, 'priority');
  const main = ownSteps(page).getByRole('button', { name: /^Main 1:/ });
  await expect.poll(() => proof.sentStops.length).toBe(1);
  await main.click();
  const picker = page.getByRole('menu', { name: 'Main 1' });
  const others = picker.getByRole('menuitemcheckbox', { name: 'Other players’ turns' });
  await others.click();
  await picker.getByRole('menuitemcheckbox', { name: 'Your turns' }).click();
  await expect(main).toHaveAccessibleName(/stops on others' turns/);
  await expect.poll(() => proof.sentStops.at(-1)!.own).not.toContain('precombat_main');
  expect(proof.sentStops.at(-1)!.others).toContain('precombat_main');
  for (const sent of proof.sentStops.slice(0, -1)) expect(sent.own).toContain('precombat_main');
  expect(proof.sentStops[1]).toMatchObject({ own: expect.arrayContaining(['precombat_main']), others: expect.arrayContaining(['precombat_main']) });
  expect(await page.evaluate(() => Object.keys(localStorage).filter((key) => key.startsWith('multiverse.game.')))).toEqual([]);
  await page.waitForTimeout(300);
  expect(proof.passed.length + proof.commands.length, 'stops govern later steps only').toBe(0);
  await others.click();
  await page.keyboard.press('Escape');
  await expect(main).not.toBeFocused();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.sentStops.at(-1)!.others).not.toContain('precombat_main');
  expect(proof.sentStops.at(-1)!.after).toBe(0);
});

test('at a limit an added stop goes to the host at once, and one taken away before Go on', async ({ page }) => {
  const proof = await host(page, 'priority', { stop: { limit: 'tokens', number: 512, go_on: { to: 1024, next: 1024, player: 0 } } });
  await ownSteps(page).getByRole('button', { name: /^Main 1: stops on your turn\./ }).click();
  const grid = page.getByRole('menu', { name: 'All stops' });
  await grid.getByRole('menuitemcheckbox', { name: "Others' turns: Main 1" }).click();
  await grid.getByRole('menuitemcheckbox', { name: 'Your turn: Main 1' }).click();
  await page.keyboard.press('Escape');
  await expect.poll(() => proof.sentStops.at(-1)?.others).toContain('precombat_main');
  await page.getByRole('button', { name: 'Go on', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ kind: 'go_on', to: 1024 }]);
  expect(proof.sentStops.at(-1)).toMatchObject({ own: expect.not.arrayContaining(['precombat_main']), after: 0 });
});

test('asked for a target, a click on a player shows their board and only the button picks them', async ({ page }) => {
  const proof = await host(page, 'target');
  const card = page.getByRole('region', { name: 'Seat 2', exact: true }), name = page.getByRole('button', { name: "Show Seat 2's board", exact: true });
  await expect(card.getByRole('button', { name: 'Choose: Seat 2', exact: true })).toBeVisible();
  // Offered or not, a board already shown stays; so does Panorama.
  for (const seat of ['Seat 4', 'Seat 2']) {
    const life = page.getByRole('region', { name: seat, exact: true }).locator('[data-play-life]'), show = page.getByRole('button', { name: `Show ${seat}'s board`, exact: true });
    for (const spot of [life, life, show]) {
      await spot.click();
      await settled(page);
      await expect(show).toHaveAttribute('aria-pressed', 'true');
    }
    await page.keyboard.press('v');
    await life.click();
    await settled(page);
    await page.getByRole('button', { name: 'Switch to focused view (V)' }).click();
  }
  await expect(name).toHaveAttribute('aria-pressed', 'true');
  await settled(page);
  expect(proof.commands).toEqual([]);
  await card.getByRole('button', { name: 'Choose: Seat 2', exact: true }).press('Enter');
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[0]] }]);
});

test('attackers pair by clicking a creature, then the player it attacks', async ({ page }) => {
  const proof = await host(page, 'attack');
  const attackers = page.getByRole('button', { name: /^Choosable: Attack\b/ });
  await expect(attackers).toHaveCount(2);
  await expect(page.getByRole('button', { name: 'No attacks', exact: true })).toBeEnabled();
  await attackers.first().click();
  await page.keyboard.press('v');
  await page.getByRole('button', { name: /Choose opponent for left mat/ }).click();
  await page.getByRole('menuitemradio', { name: /Seat 3/ }).click();
  await page.getByRole('button', { name: /^Attack with .*: Seat 3$/ }).click();
  await page.getByRole('button', { name: 'Switch to focused view (V)' }).click();
  await page.keyboard.press('v');
  await expect(page.getByRole('button', { name: /Choose opponent for left mat, currently Seat 3/ })).toBeVisible();
  expect(proof.commands).toEqual([]);
  await page.keyboard.press('v');
  const reason = page.getByText('Card 1 must attack.', { exact: true });
  await expect(page.getByTitle('Card 1 must attack', { exact: true })).toBeVisible();
  await expect(reason).toBeVisible();
  await expect(page.getByRole('button', { name: 'Attack', exact: true })).toBeDisabled();
  await expect(page.getByRole('alert')).toHaveCount(0);
  await page.route('**/draft-check', route => route.fulfill({ status: 429 }), { times: 1 });
  await page.getByRole('button', { name: /^Choosable: Attack\b/ }).first().click();
  await expect(page.getByRole('button', { name: /^Chosen: Attack\b/ })).toHaveCount(2);
  await expect(page.getByText('2 attackers', { exact: true })).toBeVisible();
  await expect(reason).toHaveCount(0);
  await page.getByRole('button', { name: 'Attack', exact: true }).click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({ answer: 'pick', picks: [[3], [3]] });
});

test('in Panorama a creature dropped on a player\'s mat attacks them; a mat it cannot attack stays dark', async ({ page }) => {
  const proof = await host(page, 'attack', { creatures: true, walker: true });
  await page.keyboard.press('v');
  const mat = (seat: string) => page.locator(`div:has(> [data-opponent-mat] > [aria-label="${seat}: battlefield"])`);
  const lift = async (id: string, onto: Locator, across = .1) => {
    await settled(page);
    const [from, to] = [(await page.locator(`[data-play-card][data-play-id="${id}"]`).boundingBox())!, (await onto.boundingBox())!];
    await page.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
    await page.mouse.down();
    await page.mouse.move(to.x + to.width * across, to.y + to.height / 2, { steps: 10 });
  };
  await lift(proof.names[1]!, mat('Seat 2'));
  await expect(mat('Seat 3')).toHaveAttribute('data-eligible', 'true');
  await expect(mat('Seat 2')).not.toHaveAttribute('data-eligible');
  await page.mouse.up();
  await lift(proof.names[0]!, mat('Seat 2'));
  await expect(mat('Seat 2')).toHaveAttribute('data-target', 'true');
  await page.mouse.up();
  for (let drop = 0; drop < 2; drop++) {
    await lift(proof.names[0]!, page.locator('[data-play-card][data-play-id="walker"]'), .5);
    await page.mouse.up();
  }
  await page.getByRole('button', { name: 'Attack', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[4], []] }]);
});

test('in Panorama the last shown opponent takes the lower place once the viewer is out, and seats swap to and from it', async ({ page }) => {
  const proof = await host(page, 'priority', { leaves: true });
  await page.keyboard.press('v');
  const mats = page.locator('[data-play-field] > div > button');
  await expect(mats).toHaveText(['Seat 2', 'Seat 3', 'Seat 4', 'You']);
  proof.release();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await menuItem(page, 'Concede…').click();
  await page.getByRole('dialog', { name: 'Concede this game?' }).getByRole('button', { name: 'Concede', exact: true }).click();
  await expect(mats).toHaveText(['Seat 2', 'Seat 3', 'Seat 4']);
  await page.getByRole('button', { name: 'Choose opponent for bottom mat, currently Seat 4' }).click();
  await page.getByRole('menuitemradio', { name: /^Seat 2/ }).click();
  await expect(mats).toHaveText(['Seat 4', 'Seat 3', 'Seat 2']);
});

test('a creature picked after another was placed holds Space until it is placed too; the button still sends', async ({ page }) => {
  const proof = await host(page, 'attack'), attack = page.getByRole('button', { name: 'Attack', exact: true });
  await page.getByRole('button', { name: /^Choosable: Attack\b/ }).nth(1).click();
  await expect(attack).toHaveAttribute('aria-keyshortcuts', 'Space');
  await page.getByRole('button', { name: /^Choosable: Attack\b/ }).first().click();
  await expect(page.getByText('Choose whom to attack')).toBeVisible();
  await expect(attack).not.toHaveAttribute('aria-keyshortcuts');
  await page.keyboard.press('Space');
  await page.waitForTimeout(200);
  expect(proof.commands).toEqual([]);
  await attack.click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[], [3]] }]);
});

test('a blocker with room for more blocks several attackers before confirming', async ({ page }) => {
  const proof = await host(page, 'block');
  await page.getByRole('button', { name: /^Choosable: Block\b/ }).click();
  const attackers = page.getByRole('button', { name: /^Choosable: Block with / });
  await expect(attackers).toHaveCount(2);
  await attackers.first().click();
  await page.getByRole('button', { name: /^Choosable: Block with / }).first().click();
  await expect(page.getByRole('button', { name: /^Chosen: Block\b/ })).toHaveCount(1);
  await expect(page.getByRole('button', { name: /^Choosable: Block with / })).toHaveCount(0);
  await expect(page.getByText('2 blocks', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Block', exact: true }).click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({ answer: 'pick', picks: [[1, 2]] });
});

test('a divided amount steps on its cards by arrow keys, Esc keeps it, and the bar holds the player and sends the split', async ({ page }) => {
  const proof = await host(page, 'divide');
  await expect(page.getByRole('spinbutton')).toHaveCount(2);
  await expect(page.getByText('1 left', { exact: true })).toBeVisible();
  const card = page.getByRole('spinbutton', { name: 'Choose: Card 1' });
  await card.focus();
  await page.keyboard.press('ArrowUp'); await page.keyboard.press('ArrowUp');
  await page.keyboard.press('Escape');
  await expect(card).toHaveAttribute('aria-valuenow', '2');
  await expect(page.getByRole('button', { name: /^Less: / })).toBeDisabled();
  await expect(page.getByText('0 left', { exact: true })).toBeVisible();
  const share = page.getByRole('textbox'), deal = page.getByRole('button', { name: 'Deal damage', exact: true });
  await share.fill('');
  await expect(deal).toBeDisabled();
  await share.fill('1');
  await deal.click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'distribute', amounts: ['2', '1', '1'] }]);
});

test('Esc takes back one pick without sending, and a refused answer keeps the picks', async ({ page }) => {
  const proof = await host(page, 'block', { refuse: true });
  await page.getByRole('button', { name: /^Choosable: Block\b/ }).click();
  for (const _ of [0, 1]) await page.getByRole('button', { name: /^Choosable: Block with / }).first().click();
  await expect(page.getByText('2 blocks', { exact: true })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByText('1 block', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: /^Choosable: Block with / }).first().click();
  await page.getByRole('button', { name: 'Block', exact: true }).click();
  await expect(page.getByText('Refused: not a legal answer')).toBeVisible();
  await expect(page.getByText('2 blocks', { exact: true })).toBeVisible();
  expect(proof.commands).toEqual([{ answer: 'pick', picks: [[1, 2]] }]);
});

test('a library search submits cards chosen in the library panel, identical ones as one tile', async ({ page }) => {
  const proof = await host(page, 'search');
  await expect(page.getByRole('searchbox', { name: 'Search cards' })).toBeFocused();
  const bar = page.getByRole('region', { name: 'Library', exact: true });
  await expect(bar.getByText('Find up to 2 cards', { exact: true })).toBeVisible();
  const copies = page.getByRole('group', { name: 'Library, 6 shown', exact: true }).getByRole('button', { name: /^Choosable: Find, 6 × / });
  await expect(bar.getByRole('button', { name: 'Find nothing', exact: true })).toBeEnabled();
  await copies.click();
  await copies.click();
  await bar.getByRole('button', { name: 'Find', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[0, 5]] }]);
});

test('which replacement applies first is chosen on the stage, its words whole, which Esc sets aside at once', async ({ page }) => {
  await page.setViewportSize({ width: 1024, height: 768 });
  const proof = await host(page, 'replace');
  await expect(page.locator('[data-stage-card]')).toHaveCount(2);
  // A choice has its button on the stage or in the bar, never both.
  const offered = page.locator('[data-play-prompt]').getByRole('button');
  await expect(offered).toHaveText(['View table']);
  const cut = () => page.locator('[data-stage-card], [data-stage-card] *').evaluateAll((all) => all.filter((e) => e.getBoundingClientRect().bottom > e.closest('[data-open]')!.getBoundingClientRect().bottom + 1
    || getComputedStyle(e).overflow !== 'visible' && e.scrollHeight > e.clientHeight).length);
  await expect.poll(cut).toBe(0);
  const face = page.locator('[data-play-popup][aria-hidden="true"]'), card = page.locator('[data-stage-card] [data-face]').first();
  await card.hover();
  await expect(face).toContainText((await card.getAttribute('aria-label'))!);
  await page.locator('[data-stage-card] [data-face]').first().focus();
  await page.keyboard.press('Escape');
  await expect(page.locator('[data-play-prompt]').getByText('Choose', { exact: true })).toBeVisible();
  await page.setViewportSize({ width: 1920, height: 1080 });
  await expect(offered).toHaveText(['Show cards', /^Card 1/, /^Card 2/]);
  // The choices go into a list under the focus: Space answers none of them.
  await offered.nth(1).focus();
  await page.keyboard.press('Tab');
  await expect(offered.nth(2)).toBeFocused();
  await page.setViewportSize({ width: 1024, height: 768 });
  const list = page.getByRole('button', { name: 'Choices', exact: true });
  await expect(list).toBeFocused();
  await page.keyboard.press('Space');
  await expect(list).toHaveAttribute('aria-expanded', 'false');
  await list.click();
  expect(proof.commands).toEqual([]);
  await page.getByRole('button', { name: 'Show cards', exact: true }).click();
  await page.locator('[data-stage-card]').nth(1).getByRole('button', { name: /^Choose / }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[1]] }]);
});

test('a combination of colours splits on its source from nothing: letters add, Shift+letter takes back, Enter confirms once none is left', async ({ page }) => {
  const proof = await host(page, 'split');
  const split = page.locator('[data-play-overlay]');
  await expect(split.getByRole('status')).toHaveText('3 left');
  for (const key of ['g', 'g', 'g', 'Shift+G', 'u', 'Enter']) await page.keyboard.press(key);
  await expect.poll(() => proof.commands).toEqual([{ answer: 'distribute', amounts: ['0', '1', '0', '0', '2'] }]);
});

test('Scry 3: keys and a drag reorder and move cards, View table and back keep the draft, Confirm sends it', async ({ page }) => {
  const proof = await host(page, 'scry', { looked: 3 });
  const order = () => page.locator('[data-stage-card]').evaluateAll((all) => all.map((e) => `${e.hasAttribute('data-lower') ? 'B' : 'T'}:${e.getAttribute('data-stage-card')}`));
  const [a, b, c] = (await order()).map((x) => x.slice(2));
  await page.locator('[data-stage-card] [data-face]').first().focus();
  await page.keyboard.press('ArrowRight');
  await expect.poll(order).toEqual([`T:${b}`, `T:${a}`, `T:${c}`]);
  await page.keyboard.press('b');
  await expect.poll(order).toEqual([`T:${b}`, `B:${a}`, `T:${c}`]);
  const face = (id?: string) => page.locator(`[data-stage-card="${id}"] [data-face]`);
  await settled(page);
  const [from, to] = [(await face(b).boundingBox())!, (await face(c).boundingBox())!];
  await page.mouse.move(from.x + 20, from.y + 20);
  await page.mouse.down();
  await page.mouse.move(to.x + 20, to.y + 20, { steps: 8 });
  await page.mouse.up();
  await expect(page.locator('[data-ghost]')).toHaveCount(0);
  await expect.poll(order).toEqual([`T:${c}`, `B:${a}`, `T:${b}`]);
  await page.getByRole('button', { name: 'View table', exact: true }).click();
  await page.keyboard.press('Escape');
  await expect.poll(order).toEqual([`T:${c}`, `B:${a}`, `T:${b}`]);
  expect(proof.commands).toEqual([]);
  await page.getByRole('button', { name: 'Confirm', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'pick', picks: [[0]] }]);
});

test('Brainstorm: row keys put two hand cards on top, in the order they stand whichever goes first, and Put on top sends them', async ({ page }) => {
  const proof = await host(page, 'put-back');
  const card = (i: number) => page.locator('[data-stage-card] [data-face]').nth(i);
  const order = () => page.locator('[data-stage-card]').evaluateAll((all) => all.map((e) => `${e.hasAttribute('data-picked') ? 'T' : 'H'}:${e.getAttribute('data-stage-card')}`));
  const [a, b] = (await order()).map((x) => x.slice(2));
  await card(1).focus();
  await page.keyboard.press('t');
  await card(0).focus();
  await page.keyboard.press('t');
  await expect.poll(async () => (await order()).slice(0, 2)).toEqual([`T:${a}`, `T:${b}`]);
  await page.getByRole('button', { name: 'Put on top', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'order', order: [0, 1] }]);
});

test('alike triggers order as one pile until it is split', async ({ page }) => {
  const proof = await host(page, 'triggers'), cards = page.locator('[data-stage-card] [data-face]');
  await expect(cards.first()).toHaveAccessibleName(/^Warden ×3/);
  await cards.nth(1).focus();
  await page.keyboard.press('ArrowLeft');
  await expect(cards.nth(1)).toHaveAccessibleName(/^Warden ×3/);
  await page.getByRole('button', { name: 'Split Warden ×3' }).click();
  await expect(cards).toHaveCount(4);
  await cards.first().press('Space');
  await expect.poll(() => proof.commands).toEqual([{ answer: 'order', order: [3, 2, 0, 1] }]);
});

test('a long list of values finds by name', async ({ page }) => {
  const types = await host(page, 'type');
  await expect(page.getByRole('searchbox', { name: 'Find: Choose a creature type', exact: true })).toBeFocused();
  await page.keyboard.press('Space');
  expect(types.commands).toEqual([]);
  await page.keyboard.type('gob');
  await page.getByRole('button', { name: 'Goblin', exact: true }).click();
  await expect.poll(() => types.commands).toEqual([{ answer: 'pick', picks: [[1]] }]);
});
