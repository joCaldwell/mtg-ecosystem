import { test as base, type BrowserContext, type Page } from '@playwright/test';

// Reuses one BrowserContext and Page per Playwright worker so Chromium and
// Firefox keep the SPA loaded across tests without 180 full document reloads.
// Switching between spec files reloads /join so module-level caches such as
// session/effects/browser.ts's presentation cache cannot leak across fixtures.
// Teardown navigates back to /join via SPA, releases the seat so the session
// stops cleanly, removes routes, clears storage/IndexedDB, and resets viewport,
// media, and pointer state.
export const test = base.extend<{ page: Page }, { sharedContext: BrowserContext; sharedPage: { page: Page; lastSpec: string } }>({
  sharedContext: [async ({ browser }, use, workerInfo) => {
    const baseURL = workerInfo.project.use.baseURL;
    const context = await browser.newContext({ ...(baseURL ? { baseURL } : {}), viewport: { width: 1280, height: 720 }, reducedMotion: 'reduce' });
    await use(context);
    await context.close();
  }, { scope: 'worker' }],
  sharedPage: [async ({ sharedContext }, use) => {
    const page = await sharedContext.newPage();
    await use({ page, lastSpec: '' });
    await page.close().catch(() => {});
  }, { scope: 'worker' }],
  page: async ({ sharedPage, baseURL }, use, testInfo) => {
    const { page } = sharedPage;
    if (sharedPage.lastSpec && sharedPage.lastSpec !== testInfo.file) {
      await page.goto('/join', { waitUntil: 'domcontentloaded' });
    }
    sharedPage.lastSpec = testInfo.file;
    try {
      await use(page);
    } finally {
      if (baseURL && page.url().startsWith(baseURL)) {
        if (!page.url().endsWith('/join')) {
          const joinLink = page.getByRole('link', { name: 'Join', exact: true });
          if (await joinLink.count().catch(() => 0)) await joinLink.click().catch(() => {});
        }
        const release = page.getByRole('button', { name: 'Release seat and clear view', exact: true });
        if (await release.count().catch(() => 0)) await release.click().catch(() => {});
      }
      await page.unrouteAll({ behavior: 'ignoreErrors' }).catch(() => {});
      if (baseURL && page.url().startsWith(baseURL)) {
        await page.evaluate(async () => {
          localStorage.clear();
          sessionStorage.clear();
          await new Promise<void>((resolve) => {
            const open = indexedDB.open('multiverse-command-journal', 1);
            open.onsuccess = () => {
              const db = open.result;
              try {
                if (db.objectStoreNames.contains('commands')) {
                  const tx = db.transaction('commands', 'readwrite');
                  tx.objectStore('commands').clear();
                  tx.oncomplete = tx.onerror = tx.onabort = () => { db.close(); resolve(); };
                  return;
                }
              } catch { /* ignore */ }
              db.close();
              resolve();
            };
            open.onerror = open.onblocked = () => resolve();
          });
        }).catch(() => {});
      }
      await page.emulateMedia({ reducedMotion: 'reduce' }).catch(() => {});
      await page.setViewportSize({ width: 1280, height: 720 }).catch(() => {});
      await page.mouse.move(0, 0).catch(() => {});
    }
  },
});

export async function gotoJoin(page: Page) {
  if (page.url().endsWith('/join')) {
    const release = page.getByRole('button', { name: 'Release seat and clear view', exact: true });
    if (await release.count()) await release.click();
    return;
  }
  const joinLink = page.getByRole('link', { name: 'Join', exact: true });
  if (await joinLink.count()) {
    await joinLink.click();
    const release = page.getByRole('button', { name: 'Release seat and clear view', exact: true });
    if (await release.count()) await release.click();
    return;
  }
  await page.goto('/join', { waitUntil: 'domcontentloaded' });
}

export { expect, test as freshTest } from '@playwright/test';
