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

test("web layering table and cross-feature barrel boundaries hold", () => {
  const problems: string[] = [];
  for (const imp of imports) {
    const layer = layerOf(imp.file), to = resolveImport(imp), toLayer = to.inSrc !== null ? layerOf(to.inSrc) : null;
    if (layer === "ui" && !to.bare && toLayer !== "ui" && !(toLayer === "design" && /\.css$/.test(imp.spec))) problems.push(`${desc(imp)}: ui violation`);
    if (layer === "mtg" && !to.bare && !["mtg", "ui", "domain"].includes(toLayer ?? "")) problems.push(`${desc(imp)}: mtg violation`);
    if (layer === "domain") {
      if (to.bare || to.server) problems.push(`${desc(imp)}: domain must be pure`);
      else if (toLayer !== "domain" && !(toLayer === "api" && imp.typeOnly)) problems.push(`${desc(imp)}: domain violation`);
    }
    if (layer === "api") {
      if (to.bare && imp.spec !== "react" && !(["@mtg-ecosystem/deck-builder/contracts", "@multiverse/game/contracts"].includes(imp.spec) && imp.typeOnly)) problems.push(`${desc(imp)}: api bare violation`);
      if (!to.bare && toLayer !== "api") problems.push(`${desc(imp)}: api layer violation`);
    }
    if (layer === "features" && to.inSrc !== null) {
      if (/^main(\.tsx?)?$/.test(to.inSrc)) problems.push(`${desc(imp)}: features must not import main.tsx`);
      const [l, target] = to.inSrc.split("/"), mine = imp.file.split("/")[1];
      if (l === "features" && target && target !== mine && !/\.[a-z]+$/.test(target) && !/^(index(\.tsx?)?)?$/.test(to.inSrc.split("/").slice(2).join("/"))) {
        problems.push(`${desc(imp)}: cross-feature must go through index.ts`);
      }
    }
  }
  assert.deepEqual(problems, [], `\n${problems.join("\n")}\n`);
});

test("product package boundaries, lazy game loading, fetch isolation and side-effect-free barrels hold", () => {
  const problems: string[] = [];
  for (const imp of imports) {
    const target = resolveImport(imp);
    if (!target.bare && target.inSrc === null) problems.push(`${desc(imp)} escapes product browser source`);
    if (imp.spec.startsWith("@mtg-ecosystem/deck-builder") && !(imp.spec === "@mtg-ecosystem/deck-builder/contracts" && imp.typeOnly && layerOf(imp.file) === "api")
      && !(imp.spec === "@mtg-ecosystem/deck-builder/playtest" && imp.file === "features/playtest/usePlaytest.ts")) {
      problems.push(`${desc(imp)} bypasses backend public contract`);
    }
    if (imp.spec.startsWith("@multiverse/game/") && !(
      (imp.typeOnly && imp.spec === "@multiverse/game/contracts" && layerOf(imp.file) === "api") ||
      (imp.typeOnly && imp.spec === "@multiverse/game/browser-host" && imp.file === "app/game-host.ts") ||
      ({ "@multiverse/game/preview": "features/game/GamePreview.tsx", "@multiverse/game/live-page": "features/live-game/LiveGamePage.tsx", "@multiverse/game/launch": "features/play/GameLaunch.tsx", "@multiverse/game/saved-games": "features/play/SavedGames.tsx" } as Record<string, string>)[imp.spec] === imp.file
    )) {
      problems.push(`${desc(imp)} bypasses hosted game surface`);
    }
  }
  assert.ok(files.length > 0 && imports.length > 0, "source walker must find files and imports");
  assert.deepEqual(problems, []);

  for (const file of ["app/Session.tsx", "app/routes.ts", "app/Sidebar.tsx", "features/auth/SignInPage.tsx"]) {
    assert.ok(existsSync(join(SRC, file)), `product must own ${file}`);
    assert.equal(existsSync(resolve(PACKAGE, "../deck-builder/web/src", file)), false);
  }
  assert.match(readFileSync(join(SRC, "app/SignedIn.tsx"), "utf8"), /lazy\(\(\) => import\("\.\.\/features\/game\/index\.ts"\)/);
  assert.deepEqual(imports.filter(i => i.spec === "@multiverse/game/preview").map(i => i.file), ["features/game/GamePreview.tsx"]);

  // DESIGN.md inventory matches ui/index.ts exports (DESIGN.md:96-97)
  const index = stripComments(readFileSync(join(SRC, "ui", "index.ts"), "utf8"));
  const exported = new Set<string>();
  for (const m of index.matchAll(/export\s*\{([^}]*)\}/g))
    for (const name of m[1].split(","))
      if (name.trim() && !/^type\s/.test(name.trim())) exported.add(name.trim().split(/\s+as\s+/).pop()!);
  const design = readFileSync(join(PACKAGE, "web", "DESIGN.md"), "utf8");
  const inventory = design.slice(design.indexOf("<!-- inventory:start -->"), design.indexOf("<!-- inventory:end -->"));
  const listed = new Set<string>();
  for (const row of inventory.split("\n").filter((l) => l.startsWith("| `")))
    for (const m of row.split("|")[1].matchAll(/`([^`]+)`/g)) listed.add(m[1]);
  assert.deepEqual([...exported].filter((n) => !listed.has(n)).sort(), [], "exported but not in DESIGN.md inventory");
  assert.deepEqual([...listed].filter((n) => !exported.has(n)).sort(), [], "in DESIGN.md inventory but not exported");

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
