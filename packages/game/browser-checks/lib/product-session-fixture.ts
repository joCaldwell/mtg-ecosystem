import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { createServer } from "node:net";
import { fileURLToPath } from "node:url";

export const repository = fileURLToPath(new URL("../../../../", import.meta.url));
export const sha256 = (bytes: string | Uint8Array) => createHash("sha256").update(bytes).digest("hex");
export const fileHash = (path: string) => sha256(readFileSync(path));
export function check(value: unknown, name: string): asserts value {
  // Never interpolate actual values, SDK errors, browser DOM or credentials.
  if (!value) throw new Error(name);
}
/** Verify `live-game` stays a dynamic chunk outside `index.html`'s transitive initial imports. */
export function isLazyLiveGameSplit(dist: string): boolean {
  const manifest = JSON.parse(readFileSync(join(dist, ".vite/manifest.json"), "utf8")) as Record<string, { isDynamicEntry?: boolean; imports?: string[] }>;
  const entry = "src/features/live-game/index.ts";
  if (manifest[entry]?.isDynamicEntry !== true) return false;
  const seen = new Set<string>(), queue = [...(manifest["index.html"]?.imports ?? [])];
  while (queue.length) {
    const next = queue.pop()!;
    if (next === entry) return false;
    if (seen.has(next)) continue;
    seen.add(next);
    for (const dep of manifest[next]?.imports ?? []) queue.push(dep);
  }
  return true;
}
export async function freePort() {
  const server = createServer();
  await new Promise<void>((done, fail) => { server.once("error", fail); server.listen(0, "127.0.0.1", done); });
  const address = server.address(); check(address && typeof address !== "string", "fixture_port");
  await new Promise<void>(done => server.close(() => done()));
  return address.port;
}
