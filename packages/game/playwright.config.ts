import os from 'node:os';
import { defineConfig } from '@playwright/test';

const port = Number(process.env.MTG_CLIENT_FIXTURE_PORT ?? 4179);
if (!Number.isInteger(port) || port < 1024 || port > 65535) throw new Error('Invalid explicit fixture port');
const defaultWorkers = Math.max(2, Math.min(8, Math.floor(os.availableParallelism() / 4)));
const workers = process.env.MTG_BROWSER_WORKERS ? Number(process.env.MTG_BROWSER_WORKERS) : defaultWorkers;
if (!Number.isInteger(workers) || workers < 1) throw new Error('Invalid explicit browser worker count');
export default defineConfig({
  testDir: './tests/browser',
  outputDir: './generated/browser-results',
  fullyParallel: true,
  workers,
  retries: 0,
  reporter: [['list'], ['json', { outputFile: './generated/browser-report.json' }]],
  use: { baseURL: `http://127.0.0.1:${port}`, viewport: { width: 1280, height: 720 }, reducedMotion: 'reduce', trace: 'retain-on-failure' },
  projects: [{ name: 'chromium', use: { browserName: 'chromium' } }, { name: 'firefox', use: { browserName: 'firefox' } }],
  webServer: { command: `node scripts/build-web.mjs && node node_modules/vite/bin/vite.js preview --port ${port}`, url: `http://127.0.0.1:${port}`, reuseExistingServer: false, timeout: 30_000 },
});
