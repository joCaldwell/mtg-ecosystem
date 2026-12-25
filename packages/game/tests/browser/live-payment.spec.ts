/** Browser contracts for live mana payment, auto-pay, convoke taps and funded sources. */
import { expect, test } from './shared-page.ts';
import { host } from './live-host.ts';

test.use({ trace: 'off', screenshot: 'off', video: 'off' });

const convoke = (...taps: [number, 'generic' | { color: string }][]) => ({ answer: 'pay', pay: { step: 'tap', picks: taps.map(([candidate, symbol]) => ({ candidate, pay: { via: 'convoke', symbol } })) } });

test('a paid cost gives way to the next decision', async ({ page }) => {
  const proof = await host(page, 'produce', { late: true, announce: true });
  proof.release();
  await page.getByRole('button', { name: 'Pay', exact: true }).first().click();
  const x = page.getByRole('textbox', { name: 'Choose', exact: true }), set = page.getByRole('button', { name: 'Pay', exact: true });
  await expect(x).toHaveValue('1');
  await x.fill('');
  await x.blur();
  await expect(x).toHaveValue('');
  await expect(set).toBeDisabled();
  await x.fill('2');
  await expect(set).toBeEnabled();
});

test('live source-bound mana payment preserves exact quantities beyond Number precision', async ({ page }) => {
  const proof = await host(page, 'payment');
  await page.getByRole('button', { name: 'Pay', exact: true }).click();
  await expect.poll(() => proof.commands.length).toBe(1);
  expect(proof.commands[0]).toEqual({ answer: 'pay', pay: { step: 'spend', units: [{ group: 0, amount: '1' }, { group: 1, amount: '9007199254740993' }] } });
});

test('mana payment lights its offered sources, and auto-pay previews and starts the advised plan', async ({ page }) => {
  const proof = await host(page, 'produce');
  await expect.poll(() => proof.advised.length).toBe(1);
  expect(proof.advised[0]).toMatchObject({ protocol_version: 2, token: 'synthetic-current-decision' });
  const lit = page.getByRole('button', { name: /^Choosable: .*auto-pay would use it for/ });
  await expect(lit).toHaveCount(3);
  await expect(page.getByRole('group', { name: /^2 generic, green, covered by advice/ })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeDisabled();
  await page.getByRole('region', { name: 'Live table', exact: true }).focus();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.payments).toMatchObject([{ token: 'synthetic-current-decision', taps: [{ candidate: 2, pay: { via: 'convoke', symbol: 'generic' } }], plan: [1, 0].map(i => ({ source: proof.names[i], option: 0, output: 0 })) }]);
  expect(proof.commands).toEqual([]);
});

test('a creature tapped for the cost pays a symbol the mana picks leave and keeps it, and with none left does nothing', async ({ page }) => {
  const options = { tappers: 'G' as const, refuse: true }, proof = await host(page, 'produce', options);
  const card = (i: number) => page.locator(`[data-play-id="${proof.names[i]}"]`), paid = page.getByRole('status').filter({ hasText: /^Paid$/ }), owes = page.getByRole('status').filter({ hasText: '1 generic left to pay' });
  const tap = (...candidates: number[]) => convoke(...candidates.map((c): [number, 'generic'] => [c, 'generic']));
  let answer = () => {}, held = Promise.resolve();
  const hold = () => { held = new Promise<void>(resolve => { answer = resolve; }); };
  await page.route('**/payment-advice', async route => { await held; await route.fallback(); });
  hold();
  await card(1).click();
  await card(2).click();
  await page.keyboard.press('Control+z');
  answer();
  await expect(card(1)).toHaveAccessibleName(/Undo .*adds green/);
  expect(proof.commands).toEqual([]);
  await card(2).click();
  await expect.poll(() => proof.commands).toEqual([tap(2)]);
  await expect(page.getByRole('button', { name: 'Undo', exact: true })).toBeEnabled();
  hold();
  await page.keyboard.press('Control+z');
  await card(2).click();
  answer();
  await expect.poll(() => proof.commands).toEqual([tap(2), convoke([2, { color: 'G' }])]);
  proof.commands.length = 0;
  options.refuse = false;
  await card(1).click();
  await card(2).click();
  await expect.poll(() => proof.commands).toEqual([tap(2)]);
  await expect(owes).toBeAttached();
  await card(0).click();
  await expect(paid).toBeAttached();
  await expect(card(3)).not.toHaveAccessibleName(/Choosable/);
  await page.keyboard.press('Control+z');
  await expect(owes).toBeAttached();
  await card(3).click();
  await expect.poll(() => proof.commands).toEqual([tap(2), tap(2, 3)]);
  await expect(paid).toBeAttached();
  await page.keyboard.press('Control+z');
  await expect.poll(() => proof.commands).toEqual([tap(2), tap(2, 3), tap(2)]);
  await expect(owes).toBeAttached();
  await card(0).click();
  await expect(paid).toBeAttached();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.payments).toMatchObject([{ plan: [{ source: proof.names[1], pays: { use: 'part', part: { color: 'G' } } }, { source: proof.names[0], pays: { use: 'part', part: 'generic' } }], reserve: [] }]);
});

test('paying from stacked lands, a dual and a Talisman counts off the stack and supports Undo', async ({ page }) => {
  const proof = await host(page, 'board');
  const plains = page.getByRole('button', { name: /^Choosable: Activate mana ability, 4 × / });
  await expect(plains).toBeVisible();
  await plains.click();
  await expect(page.getByRole('button', { name: /4 × .*, 3 of 4 untapped/ })).toBeVisible();
  const talisman = page.locator('[data-play-id="' + proof.names[6] + '"]');
  await talisman.click();
  await expect(page.getByRole('button', { name: 'black 1 damage' })).toBeVisible();
  await page.keyboard.press('Escape');
  await talisman.click();
  await page.keyboard.press('b');
  await expect(page.getByRole('button', { name: 'Pay · 1 damage' })).toBeDisabled();
  await page.getByRole('button', { name: /4 × .*, 3 of 4 untapped/ }).click();
  await expect(page.getByRole('button', { name: 'Pay · 1 damage' })).toBeEnabled();
  await page.keyboard.press('Control+z');
  expect(proof.commands).toEqual([]);
  expect(proof.payments).toEqual([]);
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: 'Pay · 1 damage' })).toBeHidden();
  await page.keyboard.press('Escape');
  await expect(page.getByTitle('Pay', { exact: true })).toHaveAttribute('aria-keyshortcuts', 'Space');
  expect(proof.commands).toEqual([]);
  await page.getByRole('button', { name: 'Cancel cast', exact: true }).click();
  await expect.poll(() => proof.commands).toEqual([{ answer: 'cancel' }]);
});

test('a filter land staged by hand asks its hybrid half after its output and stages both', async ({ page }) => {
  const proof = await host(page, 'board');
  await page.locator('[data-play-id="' + proof.names[5] + '"]').click();
  await page.getByRole('group', { name: 'Pays white or black' }).getByRole('button', { name: 'W', exact: true }).click();
  await expect.poll(() => proof.advised.at(-1)).toMatchObject({ staged: [{ source: proof.names[5], option: 0, output: 1, hybrid: ['W'], pays: { use: 'part', part: { color: 'B' } } }] });
});

test('by hand, each click pays the symbol chosen or next, reserve mana only when clicked, and Auto fills the rest', async ({ page }) => {
  const proof = await host(page, 'board', { reserve: { B: '1', R: '1' } });
  const black = page.getByRole('button', { name: 'Pay black next' }), generic = (n: number) => page.getByRole('button', { name: `Pay ${n} generic next` });
  await expect(black).toHaveAttribute('aria-current', 'step');
  await black.press('Enter');
  await expect(page.getByRole('button', { name: /^Can't pay black, 4 × / })).toBeDisabled();
  await expect(page.getByRole('button', { name: /^Red mana, 1 in reserve/ })).toBeDisabled();
  await page.getByRole('button', { name: 'Black mana, 1 in reserve, pays black' }).press('Space');
  await expect(black).toHaveCount(0);
  await expect(generic(2)).toHaveAttribute('aria-current', 'step');
  await expect(page.getByRole('button', { name: 'Black mana, 0 in reserve' })).toBeDisabled();
  await expect(page.getByRole('group', { name: /mana pool$/ }).getByRole('img', { name: '0 Black mana' })).toBeAttached();
  await expect(page.getByRole('status').filter({ hasText: '2 generic left to pay' })).toBeAttached();
  await page.getByRole('button', { name: /^Choosable: Activate mana ability, 4 × / }).click();
  await expect(generic(1)).toBeVisible();
  expect(proof.payments).toEqual([]);
  await page.getByRole('button', { name: 'Auto', exact: true }).click();
  await expect(page.getByText('Paid', { exact: true }).first()).toBeAttached();
  await page.keyboard.press('Control+z');
  await expect(generic(1)).toBeVisible();
  await page.getByRole('button', { name: 'Red mana, 1 in reserve, pays generic' }).click();
  await expect(page.getByRole('status').filter({ hasText: /^Paid$/ })).toBeAttached();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.payments).toMatchObject([{ plan: [{ pays: { use: 'part', part: 'generic' } }], taps: [], reserve: [
    { mana: { from: 'pool', group: 0 }, amount: '1', pays: { use: 'part', part: { color: 'B' } } }, { mana: { from: 'pool', group: 1 }, amount: '1', pays: { use: 'part', part: 'generic' } }] }]);
});

test('a source with a mana cost is not used before it is paid for, and mana already used can move to it', async ({ page }) => {
  const proof = await host(page, 'board', { signets: true }), card = (i: number) => page.locator(`[data-play-id="${proof.names[i]}"]`), paid = page.getByRole('status').filter({ hasText: /^Paid$/ });
  const asks = page.getByRole('status').filter({ hasText: /1 generic left to pay for / }), plains = page.getByRole('button', { name: /^Choosable: .*2 × / });
  await plains.click();
  await plains.click();
  await card(5).click();
  await expect(asks).toBeAttached();
  await expect(card(5)).not.toHaveAccessibleName(/adds/);
  await page.keyboard.press('Space');
  expect(proof.payments).toEqual([]);
  await page.getByRole('button', { name: /^Choosable: Move / }).click();
  await expect(paid).toBeAttached();
  await page.keyboard.press('Control+z');
  await expect(asks).toBeAttached();
  await page.getByRole('button', { name: /^Choosable: Move / }).click();
  await expect(paid).toBeAttached();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.payments).toMatchObject([{ plan: [{ pays: { use: 'part', part: 'generic' } }, { source: proof.names[5] }, { option: 0 }] }]);
});

test('what a source gives up is picked before it is used, goes out with the advice and with Pay, and Undo takes it back', async ({ page }) => {
  const proof = await host(page, 'board', { altar: true }), altar = page.locator(`[data-play-id="${proof.names[6]}"]`), asks = page.getByRole('status').filter({ hasText: /^Choose what to sacrifice for / });
  const taken = { source: proof.names[6], takes: [proof.names[5]] }, give = page.locator(`[data-play-id="${proof.names[5]}"]`), plains = page.getByRole('button', { name: /^Choosable: .*4 × / });
  const pick = async () => { await altar.click(); await expect(asks).toBeAttached(); await give.click(); await expect(asks).toHaveCount(0); };
  await pick();
  await expect.poll(() => proof.advised.at(-1)).toMatchObject({ staged: [taken] });
  await page.keyboard.press('Control+z');
  await expect(page.getByRole('button', { name: 'Pay black next' })).toBeVisible();
  await expect(give).not.toHaveAccessibleName(/sacrificed/);
  // Without core's answer the next click takes nothing back either.
  await page.route('**/payment-advice', route => route.fulfill({ status: 500 }));
  await pick();
  await expect(page.getByRole('button', { name: 'Retry' })).toBeVisible();
  await altar.click();
  await page.locator('[data-play-overlay]').getByRole('button').first().click();
  await expect(asks).toBeAttached();
  await expect(give).toHaveAccessibleName(/sacrificed/);
  await page.unroute('**/payment-advice');
  await altar.click();
  await page.keyboard.press('Control+z');
  await expect(give).not.toHaveAccessibleName(/sacrificed/);
  // The next click asks for another card, also before core has answered about the first.
  let answer = () => {};
  const held = new Promise<void>(resolve => { answer = resolve; });
  await page.route('**/payment-advice', async route => { await held; await route.fallback(); });
  await pick();
  await altar.click();
  answer();
  await expect(asks).toBeAttached();
  await expect(give).toHaveAccessibleName(/sacrificed/);
  await altar.click();
  await expect(asks).toHaveCount(0);
  await plains.click();
  await plains.click();
  await expect(page.getByRole('status').filter({ hasText: /^Paid$/ })).toBeAttached();
  await page.keyboard.press('Space');
  await expect.poll(() => proof.payments).toMatchObject([{ plan: [taken, {}, {}] }]);
});
