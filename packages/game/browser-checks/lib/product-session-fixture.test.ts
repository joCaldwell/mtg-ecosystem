import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { startHostedFixture } from "./product-session-fixture.ts";
test("disposable public hosted factory verifies real signed BetterAuth cookies and principal isolation", async () => {
  process.umask(0o077);
  const parent = mkdtempSync(join(tmpdir(), "product-session-auth-"));
  const fixture = await startHostedFixture({ directory: join(parent, "private") });
  try {
    assert.equal(fixture.uiRateBudget, 240); assert.equal(fixture.uiRateWindowMs, 60_000);
    const call = (path: string, cookie?: string) => fetch(fixture.origin + path, { headers: cookie ? { Cookie: `better-auth.session_token=${cookie}` } : {}, signal: AbortSignal.timeout(5_000) });
    for (const principal of [fixture.owner, fixture.foreign]) {
      const response = await call("/api/session", principal.cookie);
      assert.equal(response.status, 200);
      const session = await response.json() as { user: { id: number } };
      assert.equal(session.user.id === principal.user_id, true);
    }
    assert.equal(fixture.owner.user_id !== fixture.foreign.user_id && fixture.owner.cookie !== fixture.foreign.cookie, true);
    for (const cookie of [undefined, `${fixture.owner.cookie}invalid`]) {
      assert.equal((await call("/api/decks", cookie)).status, 401);
      const session = await (await call("/api/session", cookie)).json() as { user: unknown };
      assert.equal(session.user, null);
    }
  } finally { await fixture.close(); }
});
