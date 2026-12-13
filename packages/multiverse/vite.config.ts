import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { brotliCompressSync, constants as zlib, gzipSync } from "node:zlib";
import { schemaSha256, trackedSchema } from "../game-server/sdk/scripts/protocol-schema.mjs";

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
  }, {
    name: "precompress-assets",
    writeBundle(options, bundle) {
      if (!options.dir) return;
      for (const fileName of Object.keys(bundle)) {
        if (!fileName.startsWith("assets/") || !/\.(?:js|css|svg)$/.test(fileName)) continue;
        const full = resolve(options.dir, fileName);
        const raw = readFileSync(full);
        if (raw.length < 1024) continue;
        const br = brotliCompressSync(raw, {
          params: {
            [zlib.BROTLI_PARAM_MODE]: zlib.BROTLI_MODE_TEXT,
            [zlib.BROTLI_PARAM_QUALITY]: 11,
            [zlib.BROTLI_PARAM_SIZE_HINT]: raw.length,
          },
        });
        if (br.length < raw.length) writeFileSync(`${full}.br`, br);
        const gz = gzipSync(raw, { level: 9 });
        if (gz.length < raw.length) writeFileSync(`${full}.gz`, gz);
      }
    },
  }],
  build: { outDir: "dist", manifest: true, rollupOptions: {
    // These barrels contain re-exports only (enforced by architecture tests).
    // Discard unused exports before following the editor's dependency graph.
    treeshake: { moduleSideEffects: id => !/web\/src\/(features\/[^/]+|mtg|ui)\/index\.ts$/.test(id) },
    output: { manualChunks: {
      react: ["react", "react-dom", "react-dom/client", "react/jsx-runtime"],
      // Shared reader primitives compress together instead of shipping a chunk per control.
      "reader-ui": ["Text", "Stack", "Box", "Byline", "Eyebrow", "Chip", "Tabs", "Segmented"]
        .map(name => resolve(here, "web/src/ui", name + ".tsx")),
    } } } },
  server: {
    port: Number(process.env.DECKBUILDER_WEB_PORT ?? 5173),
    proxy: { "/api": `http://localhost:${apiPort}` },
  },
});
