// Enforces the layering table and public package boundaries in web/ARCHITECTURE.md.
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const PACKAGE = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SRC = join(PACKAGE, "web", "src");
const SERVER_SRC = join(PACKAGE, "src");

interface Import { file: string; spec: string; typeOnly: boolean; line: number; }
function walk(dir: string, out: string[] = []): string[] {
  for (const name of readdirSync(dir)) {
    const full = join(dir, name);
    if (statSync(full).isDirectory()) walk(full, out); else out.push(full);
  }
  return out;
}
const posix = (p: string) => p.split(sep).join("/");
function stripComments(source: string): string {
  return source.replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, " ")).replace(/^[ \t]*\/\/.*$/gm, "");
}
const STATIC = /\b(import|export)\s+(type\s+)?(?:[^;'"]*?\bfrom\s*)?(["'])([^"'\n]+)\3/g;
const DYNAMIC = /\bimport\s*\(\s*(["'])([^"'\n]+)\1\s*\)/g;
function extractImports(source: string, file: string): Import[] {
  const text = stripComments(source);
  const lineOf = (i: number) => text.slice(0, i).split("\n").length;
  const found: Import[] = [];
  for (const m of text.matchAll(STATIC)) found.push({ file, spec: m[4], typeOnly: !!m[2], line: lineOf(m.index!) });
  for (const m of text.matchAll(DYNAMIC)) found.push({ file, spec: m[2], typeOnly: false, line: lineOf(m.index!) });
  return found;
}

const files = walk(SRC).filter((f) => /\.(ts|tsx)$/.test(f));
const imports: Import[] = files.flatMap((f) => extractImports(readFileSync(f, "utf8"), posix(relative(SRC, f))));
const LAYERS = new Set(["design", "ui", "mtg", "domain", "api", "app", "features"]);
type Layer = "design" | "ui" | "mtg" | "domain" | "api" | "app" | "features" | "root" | "other";
const layerOf = (p: string): Layer => { const first = p.split("/")[0]; return LAYERS.has(first) ? first as Layer : p.includes("/") ? "other" : "root"; };
function resolveImport(imp: Import) {
  if (!imp.spec.startsWith(".")) return { inSrc: null as string | null, server: false, bare: true };
  const target = resolve(SRC, dirname(imp.file), imp.spec), rel = posix(relative(SRC, target));
  if (!rel.startsWith("..")) return { inSrc: rel, server: false, bare: false };
  return { inSrc: null, server: !posix(relative(SERVER_SRC, target)).startsWith(".."), bare: false };
}
const desc = (imp: Import) => `${imp.file}:${imp.line} imports "${imp.spec}"`;
test("product package boundaries, lazy game loading, fetch isolation and side-effect-free barrels hold", () => {
  const problems: string[] = [];
  for (const imp of imports) {
    const target = resolveImport(imp);
    if (!target.bare && target.inSrc === null) problems.push(`${desc(imp)} escapes product browser source`);
    // How a typed card name matches is one rule for the server's search and the page's filters.
    if (["card-names", "formats"].some(name => imp.spec === `@mtg-ecosystem/deck-builder/${name}`)) continue;
    if (imp.spec.startsWith("@mtg-ecosystem/deck-builder") && !(imp.spec === "@mtg-ecosystem/deck-builder/contracts" && imp.typeOnly && layerOf(imp.file) === "api")
      && !(imp.spec === "@mtg-ecosystem/deck-builder/playtest" && ["features/playtest/usePlaytest.ts", "features/playtest/boardStart.ts", "features/playtest/keepBoard.ts", "features/playtest/boardFixes.ts", "features/playtest/uiSync.ts", "features/playtest/playModel.ts", "features/playtest/playAdapter.ts", "features/playtest/playMenu.ts"].includes(imp.file))
      && !(imp.spec === "@mtg-ecosystem/deck-builder/playtest/session" && imp.file === "features/playtest/guestPlaytest.ts")) {
      problems.push(`${desc(imp)} bypasses backend public contract`);
    }
    if (imp.spec.startsWith("@multiverse/game/") && !(
      (imp.typeOnly && imp.spec === "@multiverse/game/contracts" && layerOf(imp.file) === "api") ||
      (imp.typeOnly && imp.spec === "@multiverse/game/browser-host" && imp.file === "app/game-host.ts") ||
      ({ "@multiverse/game/live-page": "features/live-game/LiveGamePage.tsx", "@multiverse/game/launch": "features/play/GameLaunch.tsx" } as Record<string, string>)[imp.spec] === imp.file
    )) {
      problems.push(`${desc(imp)} bypasses hosted game surface`);
    }
  }
  assert.ok(files.length > 0 && imports.length > 0, "source walker must find files and imports");
  assert.deepEqual(problems, []);

  for (const file of ["app/Session.tsx", "app/routes.ts", "app/Sidebar.tsx", "features/auth/SignInDialog.tsx"]) {
    assert.ok(existsSync(join(SRC, file)), `product must own ${file}`);
    assert.equal(existsSync(resolve(PACKAGE, "../deck-builder/web/src", file)), false);
  }

  // fetch stays in api/; public barrels contain only re-exports; shells release window scroll
  assert.deepEqual(files.filter(f => /\.tsx$/.test(f) && /\bfetch\s*\(/.test(stripComments(readFileSync(f, "utf8")))).map(f => posix(relative(SRC, f))), []);
  for (const f of files.filter(f => /(?:features\/[^/]+|mtg|ui)\/index\.ts$/.test(posix(f)))) {
    const rest = stripComments(readFileSync(f, "utf8")).replace(/export\s+(?:type\s+)?(?:\{[^}]*\}|\*)\s+from\s+["'][^"']+["'];?/g, "").trim();
    assert.equal(rest, "", `${relative(SRC, f)} must not have module side effects`);
  }
  for (const shell of ["features/phone/PhoneShell.tsx", "features/public/PublicShell.tsx", "app/TabletShell.tsx"]) {
    assert.match(readFileSync(join(SRC, shell), "utf8"), /^\s*useWindowScroll\(\);/m, `${shell} must call useWindowScroll()`);
  }
});
