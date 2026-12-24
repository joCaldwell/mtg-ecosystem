# Deck-builder operations

Kind: Runbook.

Run from `packages/deck-builder` unless marked repo root, using pinned Node (`sh scripts/engine-env.sh`).

**Standing rules:**
- Test refresh, migrations and restores on disposable copies only, never live data.
- Never copy a bare live `deck-builder.db` (WAL holds committed data); use `npm run backup` or `scripts/online-copy.mjs`.
- Never print `.env`, tokens, OAuth responses, provider/bucket credentials or `railway variable list`.

## Card refresh and backups

- `npm run refresh [-- --force]`: refreshes oracle cards/prices. Stale `meta['job:lock']` reclaims after 2 h; wait for expiry after a kill, never delete a live lock.
- `npm run backup`: online SQLite backup (14 local). Off-volume upload requires all four `BACKUP_S3_*` vars (`backups/<name>`, 14 daily + 6 monthly; jobs never touch `archive/`).
- `npm run reports`: read-only list of sent "Report a problem" rows (time, match folder, `--before`, both build IDs for [`mtg-server case`](../../docs/game-engine-server.md#exact-recovery-and-history-costs), note). Run the `mtg-server` whose `native-info` matches both IDs (in release notes); close match first. Notes are private: never commit or quote them.

### Card images

Production only. Daily refresh syncs Scryfall `grid`/`art` WebPs to `card-images-production` (ams): rebuildable cache, **no backups**; never share bucket/credentials with backups. 15 GB decimal cap includes stale keys and compressed game face index; prune after successful uploads only. On `image_cap_refused`, dry-run and compare stored vs planned bytes; if stale keys block replacement, stop writers and get owner approval to clear before reseeding. Never raise the cap for recovery.

Workstation seed requires locked Oracle input and Railway CLI linked here; reseed a changed game pin only after the new server ships and old sessions end, outside scheduled refresh. After a crash, confirm both writers stopped before removing only `catalog/sync.lock`. Stops before 10 GB; repeat to resume:

```sh
npm run images:seed -- --dry-run
npm run images:seed -- --upload
```

Refetch Scryfall mana SVGs via `node scripts/vendor-symbols.mjs`; review and commit drawings, asset prefix and native pool pins together.

### Database restore

```sh
npm run backup && npm stop
node src/cli.ts restore /private/path/post-claim-backup.db
npm start && curl --fail http://127.0.0.1:8787/api/health
```

Opens schemas 21–36; refuses others untouched. Post-claim snapshot <21: check out `04aac89ca` (admits 2–22) in a separate worktree, restore with `DECKBUILDER_DB=/tmp/old-restore.db`, open once, then restore that copy here.

Nondestructive drill and read-only online copy (repo root for `online-copy.mjs`):

```sh
DECKBUILDER_DB=/tmp/deck-builder-restore.db node src/cli.ts restore /private/path/post-claim-backup.db
DECKBUILDER_DB=/tmp/deck-builder-restore.db DECKBUILDER_DATA=/tmp/deck-builder-drill DECKBUILDER_PORT=8799 node ../multiverse/src/server.ts
node packages/deck-builder/scripts/online-copy.mjs SOURCE.db packages/deck-builder/.dev/copy/owner-online.db
```

## Tokens, variables and auth schema

Store once-shown tokens in `0600` files. Stdio lookup: `--token-file`, `DECKBUILDER_TOKEN_FILE`, `DATA_DIR/stdio-token` (local only); `--token` argv rejects.

| Variable | Secret | Hosted setting |
| --- | --- | --- |
| `DECKBUILDER_MODE` | No | `hosted` |
| `DECKBUILDER_PUBLIC_ORIGIN` | No | `https://<railway-domain>`, no slash |
| `DECKBUILDER_PORT` | No | `8787` (match Railway `PORT`) |
| `DECKBUILDER_DATA` / `DECKBUILDER_DB` | No | `/data` / `/data/deck-builder.db` |
| `DECKBUILDER_TRUST_PROXY` | No | `1` behind one overwriting ingress |
| `DECKBUILDER_INVITES_REQUIRED` | No | `1` invite-only; `0` open |
| `BETTER_AUTH_SECRET` | Yes | Stable random ≥32 chars |
| `DECKBUILDER_CLAIM_CODE` | Yes | Random ≥32 chars; delete after owner claim |
| `DECKBUILDER_OPERATOR_NAME`, `DECKBUILDER_CONTACT_EMAIL` | No | Legal identity (never commit) |
| `DISCORD_CLIENT_ID` / `DISCORD_CLIENT_SECRET` | No / Yes | Discord OAuth |
| `GOOGLE_CLIENT_ID` / `GOOGLE_CLIENT_SECRET` | No / Yes | Optional Google OAuth |
| `CARD_IMAGES_S3_ENDPOINT`, `CARD_IMAGES_S3_BUCKET` | No | Image bucket `ENDPOINT`, `BUCKET` |
| `CARD_IMAGES_S3_ACCESS_KEY`, `CARD_IMAGES_S3_SECRET_KEY` | Yes | Image bucket `ACCESS_KEY_ID`, `SECRET_ACCESS_KEY` |
| `BACKUP_S3_ENDPOINT`, `BACKUP_S3_BUCKET` | No | Optional backup bucket |
| `BACKUP_S3_ACCESS_KEY`, `BACKUP_S3_SECRET_KEY` | Yes | Required with backup bucket |

- OAuth redirects: `https://<railway-domain>/api/auth/callback/discord` (`/google`); connectors: Claude (`https://claude.ai/api/mcp/auth_callback`), ChatGPT (`https://chatgpt.com/connector_platform_oauth_redirect`).
- Keep `BETTER_AUTH_SECRET` stable (changing invalidates sessions and encrypted provider tokens). Check `X-Real-IP` / rightmost `X-Forwarded-For` on ingress changes.
- Regenerate auth SQL against in-memory DB only (never hand-edit `auth_id` or run `auth migrate`):

```sh
npx auth@1.7.13 generate --config scripts/auth-schema.ts --output <temporary.sql> --yes
```

## Railway topology and monitoring

Project `2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8`, service `94e7ffb1-12ce-4fd0-a8cc-afad081d9881`, workspace `51a41279-bc88-41a9-b0d5-4ef13a0f1a9d`.

| Environment | Branch | Public origin | Volume / bucket |
| --- | --- | --- | --- |
| production | `release` | `https://deck-builder-production-00d7.up.railway.app` | `production-data` at `/data`; `backups-production` |
| staging | `main` | `https://deck-builder-staging.up.railway.app` | `staging-data` at `/data`; `backups-staging` |

- **One replica per environment** (no sleep/serverless). Entrypoint and SSH DB commands drop to UID/GID 1000 via `setpriv --reuid=node --regid=node --init-groups`. Never run `railway config pull --include-variables`.
- Logs: `railway logs --environment production --service deck-builder --lines 200 --json`.
- UptimeRobot: 5 m check on `https://deck-builder-production-00d7.up.railway.app/api/health`.
- $25 alert: `railway usage limit set --workspace 51a41279-bc88-41a9-b0d5-4ef13a0f1a9d --target workspace --soft 25 --json`.

## Rollback, secrets and claim lifecycle

- **Stop before old-image rollback:** deployments before `b7c4ec34-dc77-47e5-acc4-ab8bbc34d235` restore old variables. Prefer fix-forward SHA or `railway redeploy --environment production --service deck-builder --yes`.
- **Never restore pre-claim snapshots** (`backups/deck-builder-2026-10-25.db` / `archive/pre-claim-deck-builder-2026-10-25.db` reset user 1 `auth_id` to `NULL`).
- Feed secrets via `--stdin` from `0600` files:

```sh
railway variable set DECKBUILDER_CLAIM_CODE --stdin --environment production --service deck-builder < ~/.config/deck-builder/claim-code
```

- Once user 1 has non-null `auth_id`, delete `DECKBUILDER_CLAIM_CODE` and redeploy. Never reset `auth_id`, reuse prod codes in staging, or copy staging creds back (provider tokens are non-portable across secrets).
- **Rotation:** personal tokens: create new, update client, verify `start_session`, revoke old. Discord: set sealed secret in **both** envs, redeploy both. `BETTER_AUTH_SECRET`: avoid; if needed, back up first and pipe in-memory value via `--stdin`. Bucket: reset env keys, set sealed, redeploy, verify a backup object.

## Move instance, stale locks and smoke tests

Give destination its own volume, origin and secrets (no copied tokens/`.env`); back it up first. Enter maintenance mode (example: `staging`) without opening SQLite:

```sh
railway environment edit --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment staging --json <<'JSON'
{"services":{"94e7ffb1-12ce-4fd0-a8cc-afad081d9881":{"deploy":{"startCommand":"node -e 'require(\"node:http\").createServer((q,s)=>{s.writeHead(q.url===\"/api/health\"?200:503);s.end(\"maintenance\")}).listen(8787,\"0.0.0.0\")'"}}}}
JSON
```

Deploy, wait for that exact deployment's `SUCCESS`, confirm `/api/health` returns `maintenance` (never old-image rollback). Pull from production **bucket**, never live file (`--key backups/...` for a specific snapshot):

```sh
railway ssh --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment production --service deck-builder -- 'setpriv --reuid=node --regid=node --init-groups node src/cli.ts backup'
node packages/deck-builder/scripts/fetch-bucket-backup.mjs --out packages/deck-builder/.dev/restore/production-bucket-backup.db
railway volume --environment staging --service deck-builder files --volume staging-data upload packages/deck-builder/.dev/restore/production-bucket-backup.db /restore-production.db --json
railway ssh --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment staging --service deck-builder -- 'setpriv --reuid=node --regid=node --init-groups node src/cli.ts restore /data/restore-production.db'
```

Verify counts, owner IDs, schema and `PRAGMA foreign_key_check` read-only, then restore start command:

```sh
railway environment edit --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment staging --json <<'JSON'
{"services":{"94e7ffb1-12ce-4fd0-a8cc-afad081d9881":{"deploy":{"startCommand":"sh /usr/local/bin/deck-builder-entrypoint node ../multiverse/src/server.ts"}}}}
JSON
```

Deploy, verify health + UID 1000 in `/proc/1/status`. Restore as `node` so DB/sidecars stay writable (repair ownership first if Node ever ran as root). Delete `/data/restore-production.db`; a new origin needs provider redirects and OAuth reconnects.

- **Stale server lock:** in maintenance container confirm no live process, back up if possible, remove `/data/deck-builder.db.server-lock`, redeploy.
- **Smoke tests:** owner browser for session/SSE, or temporary `0600` token for MCP (`start_session`), then revoke/delete; never forge cookies or impersonate.
- **Monthly offline copy (repo root):** `node packages/deck-builder/scripts/fetch-bucket-backup.mjs` → `~/.local/share/deck-builder-offline/<YYYY-MM>/` (`0700`/`0600`).

## Owner release promotion

Release-then-verify on explicit owner go only:

1. Immediately before promotion, run pre-promotion online snapshot from repo root (UID 1000, uploads to `archive/pre-promotion/`; abort on failure):

```sh
railway ssh --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment production --service deck-builder -- "setpriv --reuid=node --regid=node --init-groups node --input-type=module <<'JS'
$(cat packages/deck-builder/scripts/pre-promotion-snapshot.mjs)
JS"
```

2. Push exact reviewed SHA to `release`.
3. Wait for that exact deployment's `SUCCESS`; verify `https://deck-builder-production-00d7.up.railway.app/api/health` and live owner checks.

## Archive retirement

Retain `archive/` snapshots ≥30 days. Docs maintenance never authorizes deleting archives, snapshots, live DBs, credentials or backups.
