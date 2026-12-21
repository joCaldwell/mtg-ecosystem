#!/bin/sh
# Internal entry point, called by engine-bootstrap.sh with the selected environment.
set -eu
engine_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$engine_root"
node scripts/engine-doctor.ts --preflight
if [ -f scripts/engine-cache.py ]; then
    python3 scripts/engine-cache.py check
fi
echo 'Installing locked root, engine, parser, SDK and client dependencies (npm ci; install scripts disabled).'
# npm ci removes the selected install tree; do not run alongside another npm install.
# https://docs.npmjs.com/cli/v11/commands/npm-ci/
npm ci --workspace=@mtg-ecosystem/game-engine --workspace=@mtg-ecosystem/oracle-parser --include-workspace-root --include=dev --ignore-scripts --no-audit --no-fund
# The gate builds the game SDK from its tracked schema with the SDK's own lock.
npm --prefix packages/game-server/sdk ci --workspaces=false --ignore-scripts --no-audit --no-fund
# client-typecheck also type-checks the game client, which imports game-ui and deck-builder.
for pkg in game game-ui deck-builder; do
    npm --prefix "packages/$pkg" ci --workspaces=false --ignore-scripts --no-audit --no-fund
done
node scripts/engine-doctor.ts
echo 'Ready. Run: sh scripts/engine-env.sh npm run check:engine'
