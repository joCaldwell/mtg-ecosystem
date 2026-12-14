import { expect, test, type Request } from '@playwright/test';

test('the gallery answers in the live bar form, locally: no API request, nothing stored', async ({ page }) => {
  const requests: Request[] = [];
  page.on('request', request => requests.push(request));
  const response = await page.goto('/fixtures/decisions');
  expect(response?.headers()['content-security-policy']).toContain("form-action 'none'");
  await page.getByRole('region', { name: 'Opening hand' }).getByRole('button', { name: 'Keep 7', exact: true }).click();
  await expect(page.getByRole('region', { name: 'Last local completion' })).toContainText('"answer": "pick"');
  expect(await page.locator('select, input[type="radio"], input[type="checkbox"]').count()).toBe(0);
  expect(requests.every(request => (new URL(request.url()).origin === new URL(page.url()).origin && !/\/(v1|presentation)\/|client-config/.test(request.url())))).toBe(true);
  expect(await page.evaluate(async () => ({ local: localStorage.length, session: sessionStorage.length, databases: (await indexedDB.databases()).length, workers: (await navigator.serviceWorker.getRegistrations()).length, cache: (await caches.keys()).length, cookies: document.cookie }))).toEqual({ local: 0, session: 0, databases: 0, workers: 0, cache: 0, cookies: '' });
});
