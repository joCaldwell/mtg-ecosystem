# Build from the repository root. The existing deployment Dockerfile path stays
# stable; Multiverse owns the executable product and deck-builder is its backend.
# docker build -f packages/deck-builder/Dockerfile -t multiverse .
FROM node:26-slim@sha256:36793bcbb160a6a16cede1e62b93f84e26b78a972a8a4c0b879c1c12f22761ec AS dependencies
WORKDIR /app
COPY package.json package-lock.json ./
COPY packages/deck-builder/package.json packages/deck-builder/package.json
COPY packages/multiverse/package.json packages/multiverse/package.json
COPY packages/game-ui/package.json packages/game-ui/package.json
COPY packages/game/package.json packages/game/package.json
COPY packages/game-server/sdk/package.json packages/game-server/sdk/package.json
RUN npm ci --workspace=packages/multiverse --include-workspace-root --no-audit --no-fund

# The game SDK is built from its tracked Rust export with its own lock: no native
# build. Its node_modules stay in this stage; only dist/ and generated/ leave it.
FROM node:26-slim@sha256:36793bcbb160a6a16cede1e62b93f84e26b78a972a8a4c0b879c1c12f22761ec AS sdk
WORKDIR /app/packages/game-server/sdk
COPY packages/game-server/sdk/package.json packages/game-server/sdk/package-lock.json ./
RUN npm ci --ignore-scripts --no-audit --no-fund
COPY packages/game-server/sdk/tsconfig.json ./
COPY packages/game-server/sdk/schema schema
COPY packages/game-server/sdk/src src
COPY packages/game-server/sdk/scripts/build.mjs packages/game-server/sdk/scripts/build-browser.mjs packages/game-server/sdk/scripts/generate.mjs packages/game-server/sdk/scripts/numeric-formats.mjs packages/game-server/sdk/scripts/protocol-schema.mjs packages/game-server/sdk/scripts/standalone.mjs scripts/
RUN npm run build

# Browser bundle stage: copy only frontend inputs before `vite build` so
# backend-only edits keep the web build layer cached.
FROM dependencies AS build
COPY tsconfig.base.json ./
COPY packages/game-engine/crates/contracts/formats.json packages/game-engine/crates/contracts/formats.json
COPY packages/deck-builder/src packages/deck-builder/src
# The build context includes just the shared deck-limit reader and its runtime imports.
COPY packages/oracle-parser/src packages/oracle-parser/src
COPY packages/multiverse/web packages/multiverse/web
COPY packages/multiverse/tsconfig.json packages/multiverse/vite.config.ts packages/multiverse/
COPY packages/game-ui/src packages/game-ui/src
COPY packages/game/web/src packages/game/web/src
COPY packages/game/shared packages/game/shared
# The SDK built above must be the build of the tracked export; the site's
# protocol identity is that export's hash (scripts/protocol-schema.mjs, also
# read by the Vite config). Source policies retain their standalone validator
# runtime closure.
COPY packages/game-server/sdk/schema packages/game-server/sdk/schema
COPY packages/game-server/sdk/scripts/protocol-schema.mjs packages/game-server/sdk/scripts/protocol-schema.mjs
COPY packages/game-server/sdk/src packages/game-server/sdk/src
COPY --from=sdk /app/packages/game-server/sdk/dist packages/game-server/sdk/dist
COPY --from=sdk /app/packages/game-server/sdk/generated packages/game-server/sdk/generated
COPY packages/game/scripts/check-sdk-runtime.mjs packages/game/scripts/check-sdk-runtime.mjs
RUN node packages/game/scripts/check-sdk-runtime.mjs --tracked-schema \
    && npm exec --workspace=packages/multiverse -- vite build
COPY packages/multiverse/src packages/multiverse/src
COPY packages/game/server packages/game/server
COPY packages/deck-builder/scripts/check-runtime.mjs packages/deck-builder/scripts/check-runtime.mjs
RUN node packages/deck-builder/scripts/check-runtime.mjs --manifest \
    && node packages/deck-builder/scripts/check-runtime.mjs --manifest --package packages/multiverse \
    && node packages/deck-builder/scripts/check-runtime.mjs --manifest --package packages/game

FROM dependencies AS production-dependencies
RUN npm prune --omit=dev --workspace=packages/multiverse --include-workspace-root \
    && mkdir -p packages/deck-builder/node_modules packages/multiverse/node_modules

FROM node:26-slim@sha256:36793bcbb160a6a16cede1e62b93f84e26b78a972a8a4c0b879c1c12f22761ec AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends util-linux \
    && rm -rf /var/lib/apt/lists/*
ENV NODE_ENV=production DECKBUILDER_DATA=/data DECKBUILDER_PORT=8787
WORKDIR /app
COPY --from=production-dependencies /app/node_modules ./node_modules
COPY --from=production-dependencies /app/packages/deck-builder/node_modules ./packages/deck-builder/node_modules
COPY --from=production-dependencies /app/packages/multiverse/node_modules ./packages/multiverse/node_modules
COPY --from=production-dependencies /app/package.json ./package.json
COPY --from=build /app/packages/deck-builder/package.json ./packages/deck-builder/package.json
COPY --from=build /app/packages/game-engine/crates/contracts/formats.json ./packages/game-engine/crates/contracts/formats.json
COPY --from=build /app/packages/deck-builder/src ./packages/deck-builder/src
COPY --from=build /app/packages/oracle-parser/src/deck-limit.ts ./packages/oracle-parser/src/deck-limit.ts
COPY --from=build /app/packages/oracle-parser/src/lexer.ts ./packages/oracle-parser/src/lexer.ts
COPY --from=build /app/packages/oracle-parser/src/vocab.ts ./packages/oracle-parser/src/vocab.ts
COPY --from=build /app/packages/oracle-parser/src/parser/cursor.ts ./packages/oracle-parser/src/parser/cursor.ts
COPY --from=build /app/packages/oracle-parser/src/printed/capture.ts ./packages/oracle-parser/src/printed/capture.ts
COPY --from=build /app/packages/deck-builder/runtime-imports.json ./packages/deck-builder/runtime-imports.json
COPY --from=build /app/packages/multiverse/package.json ./packages/multiverse/package.json
COPY --from=build /app/packages/multiverse/src ./packages/multiverse/src
COPY --from=build /app/packages/multiverse/web/dist ./packages/multiverse/web/dist
COPY --from=build /app/packages/multiverse/runtime-imports.json ./packages/multiverse/runtime-imports.json
COPY --from=build /app/packages/game-server/sdk/package.json ./packages/game-server/sdk/package.json
COPY --from=build /app/packages/game-server/sdk/dist ./packages/game-server/sdk/dist
COPY --from=build /app/packages/game-server/sdk/src ./packages/game-server/sdk/src
COPY --from=build /app/packages/game-server/sdk/generated ./packages/game-server/sdk/generated
COPY --from=build /app/packages/game/runtime-imports.json ./packages/game/runtime-imports.json
COPY --from=build /app/packages/game/server ./packages/game/server
COPY --from=build /app/packages/game/shared ./packages/game/shared
# The saved replay format, which the server shares with the browser.
COPY --from=build /app/packages/game/web/src/presentation/replay-format.ts ./packages/game/web/src/presentation/replay-format.ts
# Bot decks (MTGJSON; a NOTICE beside each), read by game/server/bot-decks.ts.
COPY packages/game/data/bot-decks.json packages/game/data/NOTICE ./packages/game/data/
COPY packages/game-engine/rl/data/poolb-decks.json packages/game-engine/rl/data/NOTICE* ./packages/game-engine/rl/data/
# Pure public qualification boundary used by the product even with native off.
COPY --from=build /app/packages/game/package.json ./packages/game/package.json
COPY --from=build /app/packages/game/web/src/session/qualification.ts ./packages/game/web/src/session/qualification.ts
COPY --from=build /app/packages/game/web/src/session/qualification-public.d.ts ./packages/game/web/src/session/qualification-public.d.ts
COPY packages/game/scripts/check-sdk-runtime.mjs ./packages/game/scripts/check-sdk-runtime.mjs
COPY packages/deck-builder/scripts/container-entrypoint.sh /usr/local/bin/deck-builder-entrypoint
COPY packages/deck-builder/scripts/check-runtime.mjs ./packages/deck-builder/scripts/check-runtime.mjs
# The app imports this public SDK closure after the entrypoint switches to the
# node user.
RUN chmod -R a+rX packages/game-server/sdk/dist packages/game-server/sdk/generated \
    && node packages/deck-builder/scripts/check-runtime.mjs \
    && node packages/deck-builder/scripts/check-runtime.mjs --package packages/multiverse \
    && node packages/deck-builder/scripts/check-runtime.mjs --package packages/game \
    && node packages/game/scripts/check-sdk-runtime.mjs \
    && node --input-type=module -e "import assert from 'node:assert/strict'; import { isQualifiedProductSession } from '@multiverse/game/session-qualification'; assert.equal(isQualifiedProductSession(undefined), false)"
# Preserve the existing mounted data path and UID behavior. No database migration
# or production promotion is performed by this source ownership refactor.
RUN mkdir /data && chown node:node /data
USER node
WORKDIR /app/packages/deck-builder
EXPOSE 8787
ENTRYPOINT ["sh", "/usr/local/bin/deck-builder-entrypoint"]
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s --retries=3 \
  CMD node -e "fetch('http://127.0.0.1:'+process.env.DECKBUILDER_PORT+'/api/health').then(r=>{if(!r.ok)process.exit(1)}).catch(()=>process.exit(1))"
CMD ["node", "../multiverse/src/server.ts"]
