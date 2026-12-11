import { expect, test, type Request } from '@playwright/test';
import { isFixturePrint } from './fixture-images.ts';

test('captured mulligan completes by keyboard with explicit local-only confirmation', async ({ page, browser }, testInfo) => {
  const errors: string[] = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.goto('/fixtures/decisions');
  const captured = page.getByRole('region', { name: 'Captured foundation choice' });
  await captured.getByText('Capture provenance', { exact: true }).click();
  await expect(captured.getByText(/native Worker seat-zero observation/)).toBeVisible();
  await captured.getByText('Captured hand · 7 objects', { exact: true }).click();
  await expect(captured.getByRole('listitem')).toHaveCount(7);
  const confirm = captured.getByRole('button', { name: 'Confirm local draft' });
  await expect(confirm).toBeEnabled();
  const keep = captured.getByRole('radio', { name: 'Keep hand', exact: true });
  await captured.getByRole('link', { name: 'Open the captured table' }).focus();
  await page.keyboard.press('Tab');
  await expect(keep).toBeFocused();
  expect(await keep.evaluate(element => getComputedStyle(element).outlineStyle)).not.toBe('none');
  await page.keyboard.press('Space');
  await page.keyboard.press('ArrowDown');
  await expect(captured.getByRole('radio', { name: 'Take mulligan' })).toBeChecked();
  const card = captured.getByRole('button', { name: 'Inspect Plains', exact: true }).nth(2);
  await card.focus(); await page.keyboard.press('Enter');
  const inspector = page.getByRole('complementary', { name: 'Card inspector' });
  await expect(inspector.getByRole('heading', { name: 'Plains', exact: true })).toBeFocused();
  await expect(captured.getByRole('radio', { name: 'Take mulligan' })).toBeChecked();
  await expect(confirm).toBeEnabled();
  await page.screenshot({ path: testInfo.outputPath('gallery-inspecting-draft.png'), fullPage: true });
  // Collapsing the source hand must not strand focus when inspection closes.
  await captured.getByText('Captured hand · 7 objects', { exact: true }).click();
  await inspector.getByRole('button', { name: 'Close', exact: true }).click();
  await expect(card).toBeFocused();
  await expect(captured.getByRole('radio', { name: 'Take mulligan' })).toBeChecked();
  await captured.getByRole('radio', { name: 'Take mulligan' }).focus();
  await page.keyboard.press('Tab');
  await expect(confirm).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByText('"answer": "pick"')).toBeVisible();
  await expect(captured.getByText('Local draft only. No game action is sent.')).toBeVisible();
  expect(errors).toEqual([]);
  await testInfo.attach('browser-version', { body: browser.version(), contentType: 'text/plain' });
  await page.screenshot({ path: testInfo.outputPath('decision-gallery.png'), fullPage: true });
});
test('remote-shaped identity and candidate updates announce, discard intent and preserve stable focus', async ({ page }) => {
  await page.goto('/fixtures/decisions');
  const form = page.getByRole('group', { name: 'discard' });
  const first = form.getByRole('checkbox', { name: 'Same label Handle lab-a', exact: true });
  const second = form.getByRole('checkbox', { name: 'Same label Handle lab-b', exact: true });
  await first.check(); await second.check(); await second.focus();
  // Programmatic fixture update deliberately preserves the existing active
  // element, modeling parent-delivered immutable remote props. No game I/O.
  await page.getByRole('button', { name: 'Update candidate set' }).evaluate(element => { if (element instanceof HTMLButtonElement) element.click(); });
  await expect(second).not.toBeChecked();
  await expect(form.getByText('Selected 0, required 2')).toBeVisible();
  await second.check();
  await page.getByRole('button', { name: 'Replace decision identity' }).evaluate(element => { if(element instanceof HTMLButtonElement) element.click(); });
  await expect(second).not.toBeChecked();
  await expect(form.getByText('Selected 0, required 2')).toBeVisible();
});
test('fixture route refresh makes no API request and stores no secrets or intent', async ({ page }) => {
  const requests: Request[] = [];
  page.on('request', request => requests.push(request));
  const response = await page.goto('/fixtures/decisions');
  expect(response?.headers()['content-security-policy']).toContain("form-action 'none'");
  await page.getByRole('region', { name: 'Captured foundation choice' }).getByRole('radio', { name: 'Keep hand', exact: true }).check();
  await page.reload();
  await expect(page.getByRole('region', { name: 'Captured foundation choice' }).getByRole('radio', { name: 'Keep hand', exact: true })).not.toBeChecked();
  expect(requests.every(request => isFixturePrint(request) ||
    (new URL(request.url()).origin === new URL(page.url()).origin && !/\/(v1|presentation)\/|client-config/.test(request.url())))).toBe(true);
  expect(await page.evaluate(async () => ({ local: localStorage.length, session: sessionStorage.length, databases: (await indexedDB.databases()).length, workers: (await navigator.serviceWorker.getRegistrations()).length, cache: (await caches.keys()).length, cookies: document.cookie }))).toEqual({ local: 0, session: 0, databases: 0, workers: 0, cache: 0, cookies: '' });
});
test('payment and combat amounts require explicit exact quantities and supplied allocation totals', async ({ page }) => {
  await page.goto('/fixtures/decisions');
  const payment = page.getByRole('group', { name: 'Spend mana', exact: true }).locator('..');
  await payment.getByRole('textbox', { name: 'U Available 1', exact: true }).fill('1');
  await payment.getByRole('textbox', { name: 'C Available 9007199254740993', exact: true }).fill('9007199254740993');
  await payment.getByRole('button', { name: 'Confirm local draft' }).click();
  const receipt = page.getByRole('region', { name: 'Last local completion' });
  await expect(receipt).toContainText('"C": "9007199254740993"');
  const damage = page.getByRole('group', { name: 'Assign combat damage', exact: true }).locator('..');
  const creature = damage.getByRole('textbox', { name: /Same label.*lab-b/ });
  const player = damage.getByRole('textbox', { name: 'Seat 2', exact: true });
  await creature.fill('2'); await player.fill('2');
  await damage.getByRole('button', { name: 'Confirm local draft' }).click();
  await expect(damage.locator('p[tabindex="-1"]')).toHaveText('Assign exactly the supplied total of 5.');
  await expect(receipt).toContainText('"spend"');
  await player.fill('3');
  await damage.getByRole('button', { name: 'Confirm local draft' }).click();
  expect(JSON.parse(await receipt.locator('pre').innerText()).response).toEqual({answer:'distribute',amounts:['2','3']});
});
