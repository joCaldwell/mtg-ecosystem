import { expect, test } from '@playwright/test';
test('all repeated decision controls and table regions retain unique label targets', async ({ page }) => {
  for (const route of ['/', '/fixtures/decisions', '/join']) {
    await page.goto(route);
    expect(await page.evaluate(() => {
      const ids = [...document.querySelectorAll('[id]')].map(element => element.id);
      const missing = [...document.querySelectorAll('[aria-labelledby], [aria-describedby], label[for]')].flatMap(element => {
        const references = [element.getAttribute('aria-labelledby'), element.getAttribute('aria-describedby'), element.getAttribute('for')].filter(Boolean).join(' ').split(/\s+/).filter(Boolean);
        return references.filter(id => !document.getElementById(id));
      });
      return { duplicates: ids.filter((id, index) => ids.indexOf(id) !== index), missing };
    })).toEqual({ duplicates: [], missing: [] });
  }
});
