// Against a disposable fixture server only: read contact, tenant isolation,
// and the absence of expensive data refetches on MCP reads.
import assert from 'node:assert/strict';
import { chromium } from 'playwright-core';
import { Client, StreamableHTTPClientTransport } from '@modelcontextprotocol/client';
import { originArg, stubExternal, closeBrowser } from './lib/browser.mjs';

const base = originArg('http://127.0.0.1:8879');
const browser = await chromium.launch({ headless: true });
const client = new Client({ name: 'audit-reader', version: '1' });
let credential;
const api = async (path, method = 'GET', body, user = 3) => {
  const response = await fetch(base + path, { method, headers: { Cookie: `checks_user=${user}`, Origin: base, 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) });
  assert.equal(response.ok, true, `${method} ${path}: ${response.status}`);
  return response.json();
};
try {
  await api("/api/settings", "PUT", { sidebar_collapsed: false });
  // Finish the connection setup before subscribing. Creating a token legitimately
  // refreshes preferences, while a subsequent read should refresh only agents.
  credential = await api('/api/settings/tokens', 'POST', { label: 'Audit read-only client' });
  await client.connect(new StreamableHTTPClientTransport(new URL(base + '/mcp'), { requestInit: { headers: { Authorization: `Bearer ${credential.token}` } } }));
  await client.callTool({ name: 'start_session', arguments: {} });
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await context.addCookies([{ name: 'checks_user', value: '3', url: base }]);
  await stubExternal(context, base, { realImages: !!process.env.CHECKS_SCREENSHOT });
  const page = await context.newPage();
  await page.clock.install({ time: new Date('2026-10-20T17:00:00Z') });
  const requests = [];
  page.on('request', r => { if (r.url().includes('/api/')) requests.push(new URL(r.url()).pathname); });
  await page.goto(base + '/deck/7');
  await page.getByRole('complementary', { name: 'Sidebar' }).waitFor();
  await page.locator('[data-deck-list="true"]').waitFor();
  await page.waitForLoadState('networkidle');
  assert.equal(requests.includes('/api/settings'), false);
  assert.equal((await api('/api/preferences')).has_agent_activity, false);
  assert.ok(!(await api('/api/agents', 'GET', undefined, 2)).some(c => c.label === 'Audit read-only client'));
  // Observe the contact notification before checking which resources it refreshed.
  requests.length = 0;
  const contact = page.waitForResponse(r => r.url() === base + '/api/agents' && r.ok());
  const deck = await client.callTool({ name: 'get_deck', arguments: { deck: 7, sections: ['state'] } });
  assert.ok(deck.content.some(c => c.type === 'text' && c.text.includes('Computed state')));
  await contact;
  assert.ok(!requests.some(path => path === '/api/settings' || path === '/api/preferences' || path.startsWith('/api/decks')), requests.join(' '));
  if (process.env.CHECKS_SCREENSHOT) await page.screenshot({ path: process.env.CHECKS_SCREENSHOT });
  await api(`/api/settings/tokens/${credential.credential.id}`, 'DELETE');
  credential = undefined;
  console.log('PASS: read-only contact, tenant isolation, revocation, and no data refetch on MCP reads.');
} finally {
  if (credential) await api(`/api/settings/tokens/${credential.credential.id}`, 'DELETE');
  await client.close();
  await closeBrowser(browser);
}
