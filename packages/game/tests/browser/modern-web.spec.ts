import { expect, test } from '@playwright/test';
test('shared game table responds to its embedding container in a wide window', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/');
  const tableHeading = page.getByRole('heading', { name: 'Commander table', exact: true });
  await tableHeading.evaluate(heading => {
    const table = heading.parentElement?.parentElement?.parentElement;
    const container = table?.parentElement;
    if (container) container.style.inlineSize = '600px';
  });
  const hand = page.getByRole('region', { name: 'Your hand', exact: true });
  const decision = page.getByRole('region', { name: 'Opening hand', exact: true });
  const inspector = page.getByRole('complementary', { name: 'Card inspector' });
  const handBox = await hand.boundingBox();
  const decisionBox = await decision.boundingBox();
  await hand.getByRole('button').last().click();
  const inspectorBox = await inspector.boundingBox();
  expect(handBox && decisionBox && inspectorBox).toBeTruthy();
  expect(Math.abs(handBox!.x - decisionBox!.x)).toBeLessThan(1);
  expect(Math.abs(handBox!.width - decisionBox!.width)).toBeLessThan(1);
  expect(decisionBox!.y).toBeGreaterThan(handBox!.y);
  expect(Math.abs(inspectorBox!.y - decisionBox!.y)).toBeLessThan(1);
  await expect(decision).toHaveCount(0);
  await expect(inspector.getByRole('heading', { name: 'Plains', exact: true })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(hand.getByRole('button').last()).toBeFocused();
});

test('hand cards retain separate hit targets and scroll within their list', async ({ page }) => {
  for (const [viewportWidth, containerWidth] of [[1280, 850], [1440, 600], [1920, 850]] as const) {
    await page.setViewportSize({ width: viewportWidth, height: 900 });
    await page.goto('/');
    if (containerWidth) {
      await page.getByRole('heading', { name: 'Commander table', exact: true }).evaluate((heading, width) => {
        const container = heading.parentElement?.parentElement?.parentElement?.parentElement;
        if (container) container.style.inlineSize = `${width}px`;
      }, containerWidth);
    }
    const hand = page.getByRole('region', { name: 'Your hand', exact: true });
    const cards = hand.getByRole('button');
    const geometry = await cards.evaluateAll(elements => elements.map(element => {
      const card = element.getBoundingClientRect();
      const item = element.parentElement!.getBoundingClientRect();
      return { left: card.left, right: card.right, itemLeft: item.left, itemRight: item.right };
    }));
    expect(geometry.length).toBeGreaterThan(1);
    geometry.forEach((card, index) => {
      expect(card.left).toBeGreaterThanOrEqual(card.itemLeft - 1);
      expect(card.right).toBeLessThanOrEqual(card.itemRight + 1);
      if (index) expect(card.left).toBeGreaterThanOrEqual(geometry[index - 1]!.right);
    });
    const list = hand.getByRole('list');
    // Keep these operations in the page: Firefox's automation element-handle
    // adoption can crash on this horizontally scrollable list.
    expect(await list.evaluateAll(elements => elements.map(element => element.scrollWidth > element.clientWidth))).toEqual([true]);
    await cards.evaluateAll(elements => (elements.at(-1) as HTMLElement).focus());
    expect(await cards.evaluateAll(elements => elements.at(-1) === document.activeElement)).toBe(true);
    await expect.poll(() => list.evaluateAll(elements => elements[0]?.scrollLeft ?? 0)).toBeGreaterThan(0);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  }
});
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
