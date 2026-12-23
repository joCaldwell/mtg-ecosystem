# Deck-builder operations

Kind: Runbook.

Run from `packages/deck-builder` unless marked repo root, using pinned Node (`sh scripts/engine-env.sh`).

**Standing rules:**
- Test refresh, migrations and restores only on disposable copies, never live data.
- Never copy a bare live `deck-builder.db` (WAL holds committed data); use `npm run backup` or `scripts/online-copy.mjs`.
- Never print `.env`, tokens, OAuth responses, provider/bucket credentials or `railway variable list`.

## Card refresh and backups

- `npm run refresh [-- --force]` refreshes oracle cards and prices. Stale `meta['job:lock']` reclaims after 2 h; wait for expiry after a kill and never delete a live lock.
- `npm run backup` runs an online SQLite backup (keeps 14 local copies). Off-volume upload requires all four `BACKUP_S3_*` variables (`backups/<name>`, keeps 14 daily + 6 monthly; never touches `archive/`).
- `npm run reports` lists every sent "Report a problem", read-only: time, match folder, `--before` number and the two build IDs for [`mtg-server case`](../../docs/game-engine-server.md#exact-recovery-and-history-costs), note. The `mtg-server` to run is the one whose `native-info` prints both IDs; each GitHub release's notes name them. Close the match first. Notes are private: never commit or quote them.

### Card images

Production only. The daily refresh syncs Scryfall `grid` and `art` WebPs to `card-images-production` (ams). This is a rebuildable cache with **no backups**. Never share its bucket or credentials with backups. The 15 GB decimal cap includes stale keys and the compressed game face index. Pruning follows successful uploads only. On `image_cap_refused`, run the dry run and compare stored and planned bytes. If stale versions block replacement, stop writers and obtain owner approval to clear the image cache before reseeding. Never raise the cap for recovery.

Seed from a workstation with the locked Oracle input and Railway CLI linked to the deck-builder project in this directory. Reseed a changed game Oracle pin only once the new game server ships and old sessions end. Run outside scheduled refresh. After a crash, confirm both writers are stopped before removing only `catalog/sync.lock` from the image bucket. The seed stops before exceeding 10 GB. Repeat to resume.

```sh
npm run images:seed -- --dry-run
npm run images:seed -- --upload
```

Run `node scripts/vendor-symbols.mjs` to refetch Scryfall mana SVGs. Review and commit the drawings, asset prefix and native pool pins together.

### Database restore

```sh
npm run backup && npm stop
node src/cli.ts restore /private/path/post-claim-backup.db
npm start && curl --fail http://127.0.0.1:8787/api/health
```

This build opens schemas 21–28 and refuses others untouched. A post-claim snapshot below 21: check out `04aac89ca` (admits 2–22) in a separate worktree, restore it there with `DECKBUILDER_DB=/tmp/old-restore.db`, open it once, then restore that upgraded copy here.

Nondestructive drill and read-only online copy (from repo root for `online-copy.mjs`):

```sh
DECKBUILDER_DB=/tmp/deck-builder-restore.db node src/cli.ts restore /private/path/post-claim-backup.db
DECKBUILDER_DB=/tmp/deck-builder-restore.db DECKBUILDER_DATA=/tmp/deck-builder-drill DECKBUILDER_PORT=8799 node ../multiverse/src/server.ts
node packages/deck-builder/scripts/online-copy.mjs SOURCE.db packages/deck-builder/.dev/copy/owner-online.db
```

## Tokens, variables and auth schema

Store once-shown tokens in `0600` files. Stdio lookup order: `--token-file`, `DECKBUILDER_TOKEN_FILE`, `DATA_DIR/stdio-token` (`--token` argv rejects).

| Variable | Secret | Hosted setting |
| --- | --- | --- |
| `DECKBUILDER_MODE` | No | `hosted` |
| `DECKBUILDER_PUBLIC_ORIGIN` | No | Exact `https://<railway-domain>`, no slash |
| `DECKBUILDER_PORT` | No | `8787` (match Railway `PORT`) |
| `DECKBUILDER_DATA` / `DECKBUILDER_DB` | No | `/data` / `/data/deck-builder.db` |
| `DECKBUILDER_TRUST_PROXY` | No | `1` only behind one overwriting ingress |
| `DECKBUILDER_INVITES_REQUIRED` | No | `1` invite-only; `0` open |
| `BETTER_AUTH_SECRET` | Yes | Stable random ≥32 chars |
| `DECKBUILDER_CLAIM_CODE` | Yes | Random ≥32 chars; delete after owner claim |
| `DECKBUILDER_OPERATOR_NAME`, `DECKBUILDER_CONTACT_EMAIL` | No | Legal page identity (never commit) |
| `DISCORD_CLIENT_ID` / `DISCORD_CLIENT_SECRET` | No / Yes | Discord OAuth app |
| `GOOGLE_CLIENT_ID` / `GOOGLE_CLIENT_SECRET` | No / Yes | Optional Google OAuth pair |
| `CARD_IMAGES_S3_ENDPOINT`, `CARD_IMAGES_S3_BUCKET` | No | Image bucket references `ENDPOINT`, `BUCKET` |
| `CARD_IMAGES_S3_ACCESS_KEY`, `CARD_IMAGES_S3_SECRET_KEY` | Yes | Image bucket references `ACCESS_KEY_ID`, `SECRET_ACCESS_KEY` |
| `BACKUP_S3_ENDPOINT`, `BACKUP_S3_BUCKET` | No | Optional backup bucket |
| `BACKUP_S3_ACCESS_KEY`, `BACKUP_S3_SECRET_KEY` | Yes | Required with backup bucket |

- Register exact OAuth redirects: `https://<railway-domain>/api/auth/callback/discord` (and `/google` if enabled); connector callbacks for Claude (`https://claude.ai/api/mcp/auth_callback`) and ChatGPT (`https://chatgpt.com/connector_platform_oauth_redirect`).
- Keep `BETTER_AUTH_SECRET` stable: changing it invalidates sessions and encrypted provider tokens. Verify `X-Real-IP` / rightmost `X-Forwarded-For` on ingress changes.
- Regenerate auth SQL against an in-memory DB only (never touch `auth_id` by hand or run `auth migrate`):

```sh
npx auth@1.7.13 generate --config scripts/auth-schema.ts --output <temporary.sql> --yes
```

## Railway topology and monitoring

Project `2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8`, service `94e7ffb1-12ce-4fd0-a8cc-afad081d9881`, workspace `51a41279-bc88-41a9-b0d5-4ef13a0f1a9d`.

| Environment | Branch | Public origin | Volume / bucket |
| --- | --- | --- | --- |
| production | `release` | `https://deck-builder-production-00d7.up.railway.app` | `production-data` at `/data`; `backups-production` |
| staging | `main` | `https://deck-builder-staging.up.railway.app` | `staging-data` at `/data`; `backups-staging` |

- Run **one replica per environment** (no sleep/serverless).
- Entrypoint and SSH DB commands drop privileges via `setpriv --reuid=node --regid=node --init-groups` (UID/GID 1000).
- Never run `railway config pull --include-variables`.
- Inspect JSON logs: `railway logs --environment production --service deck-builder --lines 200 --json`.
- External monitor (UptimeRobot): 5 m HTTP check on `https://deck-builder-production-00d7.up.railway.app/api/health`.
- Workspace soft alert is $25: `railway usage limit set --workspace 51a41279-bc88-41a9-b0d5-4ef13a0f1a9d --target workspace --soft 25 --json`.

## Rollback, secrets and claim lifecycle

- **Stop before old-image rollback:** any production deployment before `b7c4ec34-dc77-47e5-acc4-ab8bbc34d235` restores old variables. Prefer a fix-forward SHA or `railway redeploy --environment production --service deck-builder --yes`.
- **Never restore pre-claim snapshots** (`backups/deck-builder-2026-10-25.db` / `archive/pre-claim-deck-builder-2026-10-25.db` reset user 1 `auth_id` to `NULL`).
- Feed secrets via `--stdin` from `0600` files:

```sh
railway variable set DECKBUILDER_CLAIM_CODE --stdin --environment production --service deck-builder < ~/.config/deck-builder/claim-code
```

- After claim confirms user 1 has non-null `auth_id`, delete `DECKBUILDER_CLAIM_CODE` and redeploy. Never reset `auth_id` or reuse production codes in staging; provider tokens are not portable across secrets, so never copy staging credentials back.
- **Rotation:** personal tokens: create new, update client, verify `start_session`, revoke old. Discord: set the sealed secret in **both** environments and redeploy both. `BETTER_AUTH_SECRET`: avoid; if required, back up first and pipe an in-memory value to `railway variable set ... --stdin`. Bucket: reset that environment's keys, set sealed, redeploy, verify a backup object.

## Move instance, stale locks and smoke tests

Give the destination its own volume, origin and secrets (no copied tokens or `.env`) and back it up first. Then enter maintenance mode (example destination `staging`) to hold the volume without opening SQLite:

```sh
railway environment edit --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment staging --json <<'JSON'
{"services":{"94e7ffb1-12ce-4fd0-a8cc-afad081d9881":{"deploy":{"startCommand":"node -e 'require(\"node:http\").createServer((q,s)=>{s.writeHead(q.url===\"/api/health\"?200:503);s.end(\"maintenance\")}).listen(8787,\"0.0.0.0\")'"}}}}
JSON
```

Deploy, wait for that exact deployment's `SUCCESS` and confirm `/api/health` returns `maintenance` (never an old-image rollback). Pull from the production **bucket**, never the live file:

```sh
railway ssh --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment production --service deck-builder -- 'setpriv --reuid=node --regid=node --init-groups node src/cli.ts backup'
node packages/deck-builder/scripts/fetch-bucket-backup.mjs --out packages/deck-builder/.dev/restore/production-bucket-backup.db
railway volume --environment staging --service deck-builder files --volume staging-data upload packages/deck-builder/.dev/restore/production-bucket-backup.db /restore-production.db --json
railway ssh --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment staging --service deck-builder -- 'setpriv --reuid=node --regid=node --init-groups node src/cli.ts restore /data/restore-production.db'
```

Pass `--key backups/...` for a specific snapshot. Verify counts, owner IDs, schema and `PRAGMA foreign_key_check` read-only. Restore the normal start command with the same `railway environment edit` call:

```sh
railway environment edit --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment staging --json <<'JSON'
{"services":{"94e7ffb1-12ce-4fd0-a8cc-afad081d9881":{"deploy":{"startCommand":"sh /usr/local/bin/deck-builder-entrypoint node ../multiverse/src/server.ts"}}}}
JSON
```

Deploy, verify health + UID 1000 in `/proc/1/status`. Restore as node so the database and sidecars stay service-writable; if Node ever ran as root, repair ownership first. Delete the uploaded restore file; a different origin needs provider redirects and OAuth reconnects.

- **Stale server lock:** in maintenance container confirm no live process, back up if possible, remove `/data/deck-builder.db.server-lock`, redeploy. `meta['job:lock']` uses its 2 h expiry.
- **Smoke tests:** use owner browser for session/SSE or a temporary `0600` token file for MCP (`start_session`), then revoke and delete; never forge cookies or impersonate.
- **Monthly offline copy (repo root):** `node packages/deck-builder/scripts/fetch-bucket-backup.mjs` writes `~/.local/share/deck-builder-offline/<YYYY-MM>/` (`0700`/`0600`).

## Owner release promotion

Release-then-verify on explicit owner go only:

1. Immediately before promotion, run the pre-promotion online snapshot from repo root (UID 1000, uploads to `archive/pre-promotion/`; never promote if it fails):

```sh
railway ssh --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment production --service deck-builder -- "setpriv --reuid=node --regid=node --init-groups node --input-type=module <<'JS'
$(cat packages/deck-builder/scripts/pre-promotion-snapshot.mjs)
JS"
```

2. Push the exact reviewed SHA to `release`.
3. Wait for that exact deployment's `SUCCESS` and verify `https://deck-builder-production-00d7.up.railway.app/api/health` and live owner checks.

## Archive retirement

Automatic jobs never touch `archive/`. Retain pre-change snapshots ≥30 days. Documentation maintenance never authorizes deleting archives, snapshots, live DBs, credentials or backups.
