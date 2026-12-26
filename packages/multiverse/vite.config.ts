import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { brotliCompress, constants as zlib, gzip } from "node:zlib";
import { schemaSha256, trackedSchema } from "../game-server/sdk/scripts/protocol-schema.mjs";

const brotliCompressAsync = promisify(brotliCompress);
const gzipAsync = promisify(gzip);

// DECKBUILDER_PORT moves the API server (scripts/dev.mjs passes it on), so the
// proxy follows it rather than assuming 8787.
const apiPort = Number(process.env.DECKBUILDER_PORT ?? 8787);
const here = dirname(fileURLToPath(import.meta.url));

export default defineConfig({
  root: "web",
  publicDir: resolve(here, "../game-ui/src/symbols"),
  // Moving product source must not move or silently replace operator dotenv
  // configuration. Preserve the original Vite environment-file location.
  envDir: resolve(here, "../deck-builder/web"),
  // Shared source packages use the host React runtime, never their local harness installs.
  resolve: { dedupe: ["react", "react-dom"] },
  plugins: [react(), {
    name: "protocol-meta",
    transformIndexHtml() {
      const hash = schemaSha256(readFileSync(trackedSchema.protocol));
      return [{ tag: "meta", attrs: { name: "multiverse-protocol", content: hash }, injectTo: "head" }];
    },
  }, {
    name: "no-game-server-runtime",
    generateBundle() {
      for (const id of this.getModuleIds()) {
        if (/[/\\]game[/\\]server[/\\]/.test(id) || id.startsWith("node:") || id.includes("browser-external")) throw new Error("Server runtime entered product browser bundle");
      }
    },
  }, (() => {
    let outDir = "";
    return {
      name: "precompress-assets",
      configResolved(config) {
        outDir = resolve(config.root, config.build.outDir);
      },
      async closeBundle() {
        const assetsDir = resolve(outDir, "assets");
        if (!outDir || !existsSync(assetsDir)) return;
        const files = readdirSync(assetsDir, { withFileTypes: true })
          .filter(entry => entry.isFile() && /\.(?:js|css|svg)$/.test(entry.name))
          .map(entry => resolve(assetsDir, entry.name));
        await Promise.all(files.map(async full => {
          const raw = readFileSync(full);
          if (raw.length < 1024) return;
          const [br, gz] = await Promise.all([
            brotliCompressAsync(raw, {
              params: {
                [zlib.BROTLI_PARAM_MODE]: zlib.BROTLI_MODE_TEXT,
                [zlib.BROTLI_PARAM_QUALITY]: 10,
                [zlib.BROTLI_PARAM_SIZE_HINT]: raw.length,
              },
            }),
            gzipAsync(raw, { level: 9 }),
          ]);
          if (br.length < raw.length) writeFileSync(`${full}.br`, br);
          if (gz.length < raw.length) writeFileSync(`${full}.gz`, gz);
        }));
      },
    };
  })()],
  build: { outDir: "dist", manifest: true, rollupOptions: {
    // These barrels contain re-exports only (enforced by architecture tests).
    // Discard unused exports before following the editor's dependency graph.
    treeshake: { moduleSideEffects: id => !/web\/src\/(features\/[^/]+|mtg|ui)\/index\.ts$/.test(id) },
    output: {
      manualChunks(id) {
        const p = id.replace(/\\/g, "/");
        if (/\/node_modules\/(?:react|react-dom|scheduler)\//.test(p)) return "react";
        // Public decks use commander for cover art and KeyValue for mana stats.
        // Invites use Avatar. Keep these out of the editor controls below.
        if (
          p.includes("vite/preload-helper")
          || /\/web\/src\/ui\/(?:Text|TextField|TextArea|Stepper|Stack|Box|Byline|Eyebrow|Chip|Tabs|Segmented|EmptyState|IconButton|Banner|hooks|useNearView|useLocalStorage|floating|tokens|Button|Icon|Loading|Toast|ErrorPanel|ErrorLine|Chevron|Dot|Kbd|KeyValue|Meter|Row|Section|Spacer|Page|Dialog|internal)\.(?:ts|tsx)$/.test(p)
          || /\/web\/src\/mtg\/(?:Avatar|RichText|InlineText|CardRef|ManaCost|ManaSymbol|TokenRow|ColorIdentity|DeckCard|DeckPlate|DeckArt|CardHover|CardLookup|CardHoverView|Price|cardImage)\.(?:ts|tsx)$/.test(p)
          || /\/game-ui\/src\/symbol-base\.ts$/.test(p)
          || /\/(?:deck-builder\/src\/formats\.ts|contracts\/formats\.json)$/.test(p)
          || /\/web\/src\/domain\/(?:art|commander|power|price|tokens|time|cards|deckCategory|visibility|grouping|deckSearch|marks|readOnlyDeck|inbox|changeReview)\.(?:ts|tsx)$/.test(p)
          || /\/web\/src\/app\/(?:breakpoints|windowScroll|BrandMark|Session|routes|CardProviders|ErrorBoundary|routeAccessibility)\.(?:ts|tsx)$/.test(p)
          || /\/web\/src\/api\/(?:transport|reader|guest-mode)\.(?:ts|tsx)$/.test(p)
          || /\/web\/src\/features\/deck\/(?:DeckListStore|DeckUi)\.(?:ts|tsx)$/.test(p)
        ) return "reader-ui";
        // Signed-in app shell, providers and API client stay strictly out of
        // the public entry bundle while avoiding dozens of tiny shell chunks.
        if (
          /\/web\/src\/api\/(?:client|guest-client|guest-library|live|request-budget|useQuery|useCardSearch|usePlayable|useGameServers|useTokenPrintings)\.(?:ts|tsx)$/.test(p)
          || /\/web\/src\/app\/(?:Providers|SignedIn|AppShell|Sidebar|Folders|FolderGroups|FolderDialog|Inbox|Preferences|Focus|TabletShell|GuestLibrary|PlaySetup|useReportFocus|useSignOut|deck-image-cache)\.(?:ts|tsx)$/.test(p)
        ) return "app-shell";
        // Keep the forwardRef fields above with the shared UI. Otherwise the barrel
        // loads this chunk eagerly and deferring it changes the focus style order.
        if (
          /\/web\/src\/ui\/(?:Select|MultiSelect|Menu|ContextMenu|ConfirmDialog|Explainer|Popover|Checkbox|Field|DiffView|Table|ClickableRow|CounterControl|ResizeHandle|PageHeader|SplitPane|useHotkeys)\.(?:ts|tsx)$/.test(p)
          || /\/web\/src\/mtg\/(?:CardResult|DeckThumbnail)\.(?:ts|tsx)$/.test(p)
          || /\/web\/src\/domain\/(?:familyOrder|folders|liveFilter|search|selection)\.(?:ts|tsx)$/.test(p)
        ) return "app-ui";
      },
    } } },
  server: {
    port: Number(process.env.DECKBUILDER_WEB_PORT ?? 5173),
    proxy: { "/api": `http://localhost:${apiPort}` },
  },
});
