import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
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
