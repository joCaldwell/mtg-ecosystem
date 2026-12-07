# Deck-builder operations

Kind: Runbook.

Run from `packages/deck-builder` unless marked repo root, under pinned Node
(`scripts/engine-env.sh`). Connections use WAL, FKs and 5s busy timeout. Launch
commands delegate to Multiverse's process manager (preserving data, dotenv and
`.dev` PID/log paths); direct entrypoint is `node ../multiverse/src/server.ts`.
The [spec](../../docs/deck-builder-spec.md) owns behavior, auth, OAuth, rate limits
and logging; this runbook owns operator procedures.

Standing rules: test refresh, migrations and restores only on disposable copies,
never live data. Never copy a bare `deck-builder.db` from a running server (WAL
holds committed data); use `npm run backup` or `scripts/online-copy.mjs`. Snapshots
carry hashed creds, revocations and deleted content — after restoring an older one,
repeat later erasures/revocations (once-shown secrets cannot be recovered). Never
print `.env`, tokens, OAuth responses, provider/bucket creds or `railway variable list`.

## Card refresh and scheduled jobs

The web process schedules child jobs; it never ingests bulk data itself.

- `npm run refresh [-- --force]` refreshes oracle cards then prices on a separate
  connection (`--force` bypasses cache freshness and unchanged-price check; Settings
  enqueues without `--force`).
- Oracle bulk caches in `DATA_DIR/.scryfall-cache/oracle-cards.json` for 24h
  (separate from parser cache); prices stream without caching.
- Refresh runs on boot when card/price data or price-store marker is stale/missing,
  then daily; backup runs at 02:00 UTC (or next 30s tick when overdue); failed jobs
  retry after 1h. One job runs at a time; queued requests coalesce.
- `GET /api/settings`, Settings, Admin Settings and `GET /api/admin` expose job
  status/queue (`last_success_at` and `stale` >36h or never for backup). CLI runs
  write the same status; hosted failures emit one redacted `job_error`.
- `meta['job:lock']` is an atomic SQLite lease shared by refresh/backup (incl. CLI).
  Leases >2h reclaim; release drops only the holder's lease. Wait for expiry after a
  kill; never delete a live job's lock.
- Truncation, retirement and atomic publish follow spec §§4.1, 4.4–4.5. Audit quotes:
  `SELECT store, currency, count(*) FROM card_prices JOIN cards USING(oracle_id) GROUP BY store, currency;`

Local `GET /api/health` returns `{ ok, schema_version, cards, last_ingest }`
(hosted: spec §10.1); checks liveness/data date, not Scryfall or bucket access.

## Consistent backups

```sh
npm run backup
```

Online SQLite backup (including committed WAL) atomically writes
`DATA_DIR/backups/deck-builder-YYYY-MM-DDTHH-mm-ss-SSSZ-<uuid>.db`, keeping 14 local
snapshots (budget disk for 14 + 1 in-flight + live DB/WAL + cache).

Off-volume upload requires all four: `BACKUP_S3_ENDPOINT`, `BACKUP_S3_BUCKET`,
`BACKUP_S3_ACCESS_KEY`, `BACKUP_S3_SECRET_KEY` (`@aws-sdk/client-s3` →
`backups/<name>`, region `auto`, path-style). Partial config or upload error fails
the job while keeping the local copy. After upload + full listing, remote retention
keeps newest per last 14 UTC days and 6 UTC months plus newest upload. `archive/`
and unknown keys are untouched; failed uploads/listings never prune. Inspect
deployed code before relying on retention changes; docs never authorize bucket cleanup.

## Restore drill

Restore replaces the destination DB: back up first, then stop the server. Validates
integrity, FKs and schema on a temp online copy, prints deck count, checkpoints
stopped destination and atomically renames into place. Running servers/active jobs
block via `.server-lock` (dead PIDs reclaim); restored job leases clear and
interrupted jobs mark failed.

```sh
npm run backup
npm stop
node src/cli.ts restore /private/path/post-claim-backup.db
npm start
curl --fail http://127.0.0.1:8787/api/health
```

Nondestructive drill (verify counts/contents at `:8799`, then stop — one server per DB):

```sh
DECKBUILDER_DB=/tmp/deck-builder-restore.db node src/cli.ts restore /private/path/post-claim-backup.db
DECKBUILDER_DB=/tmp/deck-builder-restore.db DECKBUILDER_DATA=/tmp/deck-builder-drill DECKBUILDER_PORT=8799 node ../multiverse/src/server.ts
curl --fail http://127.0.0.1:8799/api/health
```

Read-only online copy (0600, never overwrites) from repo root:

```sh
node packages/deck-builder/scripts/online-copy.mjs SOURCE.db packages/deck-builder/.dev/copy/owner-online.db
```

## Environment and tokens

Local defaults: `data/`, `DATA_DIR/deck-builder.db`, port 8787, dev web 5173
(`DECKBUILDER_DATA`, `DECKBUILDER_DB`, `DECKBUILDER_PORT`, `DECKBUILDER_WEB_PORT`).
Local UI is implicit user 1; MCP always needs a bearer. Store once-shown Settings
tokens in mode 0600 files. Stdio shim neither recovers nor mints secrets:

```sh
node /absolute/path/to/packages/deck-builder/src/mcp/stdio.ts --name my-agent --token-file /private/path/to/token
```

Lookup order: `--token-file`, `DECKBUILDER_TOKEN_FILE`, `DATA_DIR/stdio-token`
(missing fails; `--token` argv rejects). First local migration hashes legacy
`agent-token`, binds drafts and renames to `stdio-token` (0600); hosted never
imports a laptop token. Rehearse migrations on an online copy + copied private token
with explicit DB/DATA overrides.

## Hosted variables, secrets and provider redirects

Process env only; local `.env` (0600, ignored) loads via
`node --env-file=.env ../multiverse/src/server.ts`.

| Variable | Secret? | Hosted setting |
| --- | --- | --- |
| `DECKBUILDER_MODE` | No | `hosted` |
| `DECKBUILDER_PUBLIC_ORIGIN` | No | Exact `https://<railway-domain>`, no slash |
| `DECKBUILDER_PORT` | No | `8787`; match Railway `PORT=8787` / target port |
| `DECKBUILDER_DATA` | No | `/data` (persistent volume) |
| `DECKBUILDER_DB` | No | Optional; defaults to `/data/deck-builder.db` |
| `DECKBUILDER_TRUST_PROXY` | No | `1` only behind trusted Railway ingress |
| `DECKBUILDER_INVITES_REQUIRED` | No | `1` for beta; `0` opens signup |
| `BETTER_AUTH_SECRET` | Yes | Random stable ≥32 chars |
| `DECKBUILDER_CLAIM_CODE` | Yes | Random ≥32 chars; delete after owner claim |
| `DECKBUILDER_OPERATOR_NAME` | No | Required public operator name (legal pages) |
| `DECKBUILDER_CONTACT_EMAIL` | No | Required public contact email (legal pages) |
| `DISCORD_CLIENT_ID` | No | Discord app ID |
| `DISCORD_CLIENT_SECRET` | Yes | Discord app secret |
| `GOOGLE_CLIENT_ID` | No | Optional (requires both Google vars) |
| `GOOGLE_CLIENT_SECRET` | Yes | Optional Google secret |
| `BACKUP_S3_ENDPOINT`, `BACKUP_S3_BUCKET` | No | Optional off-volume backup destination |
| `BACKUP_S3_ACCESS_KEY`, `BACKUP_S3_SECRET_KEY` | Yes | Required with backup destination |

No Sentry; distinct environments use distinct secrets; never commit operator identity.

Register exact OAuth redirects before using a Railway domain:
`https://<railway-domain>/api/auth/callback/discord` (keep
`http://localhost:8787/api/auth/callback/discord` for isolated tests) and, if using
Google, `.../callback/google`. Domain changes alter issuer/resource (reconnect OAuth
clients and re-sign-in). Connector metadata:
[Claude](https://claude.ai/oauth/mcp-oauth-client-metadata)
(`https://claude.ai/api/mcp/auth_callback`),
[ChatGPT](https://chatgpt.com/oauth/client.json)
(`https://chatgpt.com/connector_platform_oauth_redirect`,
[flow](https://developers.openai.com/plugins/build/auth#oauth-flow)); CIMD/DCR in
spec §17.7.

Keep `BETTER_AUTH_SECRET` stable (sessions + encrypted provider tokens). TLS ends at
Railway; trust proxy headers only behind one overwriting ingress — verify X-Real-IP
/ rightmost XFF incl. IPv6 on new ingress
([network specs](https://docs.railway.com/networking/public-networking/specs-and-limits))
and add no untrusted route. Health check: `/api/health`
([healthcheck hostname](https://docs.railway.com/deployments/healthchecks#healthcheck-hostname))
on `PORT`.

## Account lifecycle and auth schema

Settings exports/deletes accounts (spec §17.5). No impersonation or manual `auth_id`
edits; delete any pre-claim identity via its UI before claiming user 1. Regenerate
auth SQL against an **in-memory** DB and diff `src/migrations/auth-v12.sql` (never
production or `auth migrate`):

```sh
npx auth@1.7.13 generate --config scripts/auth-schema.ts --output <temporary.sql> --yes
```

## Railway private beta: topology and releases

Project **deck-builder** (`2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8`), service
**deck-builder** (`94e7ffb1-12ce-4fd0-a8cc-afad081d9881`), workspace
`51a41279-bc88-41a9-b0d5-4ef13a0f1a9d`. Never mutate another linked project.

| Environment | Branch | Public origin | Volume / bucket |
| --- | --- | --- | --- |
| production | `release` | `https://deck-builder-production-00d7.up.railway.app` | `production-data`, 5000 MB at `/data`; `backups-production` |
| staging | `main` | `https://deck-builder-staging.up.railway.app` | `staging-data`, 5000 MB at `/data`; `backups-staging` |

**One replica per environment** (in-memory rate limits, single SQLite writer), no
sleep/serverless; web process schedules child jobs on the same volume. **Production
is primary**: never deploy a local DB over hosted data; migrations preserve/backfill
all content (D19). Production releases an explicit owner-verified SHA on `release`
([promotion](#owner-release-promotion)); staging tracks `main`.

Build from root: `docker build -f packages/deck-builder/Dockerfile -t deck-builder .`
(`node:26-slim`, Vite build, `node ../multiverse/src/server.ts`, prod deps only,
`HEALTHCHECK` `/api/health:8787`). `.dockerignore` allowlists runtime/SDK inputs
only (no `.env`, DBs, tokens, caches, tests, `.git`); qualified SDK and generated
manifests are prepared first through their owning procedures (the image never
generates them); final-image checks verify SDK
hashes and public imports. Verify the actual image before promotion.

Image defaults to `USER node`; Railway requires `RAILWAY_RUN_UID=0` for root-owned
volumes, so entrypoint prepares `/data` then `exec setpriv --reuid=node --regid=node --init-groups ...`
(UID/GID 1000). Prefix SSH DB commands with the same `setpriv`; never leave root
Node running ([volume permissions](https://docs.railway.com/volumes/reference)).

Infra lives in `.railway/railway.ts` (CLI 5.63.1; `railway@3.16.0`, `npm ci --prefix .railway`),
selecting `release`/`main`, keeping secrets via `preserve()`, storing no creds/domains
and setting `deploy.drainingSeconds: 30`
([teardown](https://docs.railway.com/deployments/deployment-teardown)). Plan before
applying and review every delete:

```sh
railway link --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment staging --service deck-builder && railway config plan
railway link --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment production --service deck-builder && railway config plan
```

Never run `config pull --include-variables` (writes unsealed secrets). Graphs omit
claim codes; billing alerts and native backups live outside config-as-code.

## Logs and monitoring

Request IDs correlate logs and never authorize. Railway owns
[log retention](https://docs.railway.com/observability/logs) and parses JSON:

```sh
railway logs --environment production --service deck-builder --lines 200 --json | jq 'select(.user_id == 1 or (.message // "" | contains("user_id")))'
```

External monitor (owner action, UptimeRobot): HTTP(s) `deck-builder production` on
`https://deck-builder-production-00d7.up.railway.app/api/health` (5m; optional
staging). Watch Settings job failures and backup age. Workspace **soft email alert
is $25** (leave hard caps alone):

```sh
railway usage limit status --workspace 51a41279-bc88-41a9-b0d5-4ef13a0f1a9d --target workspace --json
railway usage limit set --workspace 51a41279-bc88-41a9-b0d5-4ef13a0f1a9d --target workspace --soft 25 --json
```

Native volume [backups](https://docs.railway.com/volumes/backups) require Pro (not
enabled; if upgraded, enable Daily + Weekly without replacing online backups/drills).

## Rollback and restore safety

**Stop before an old-image rollback.** Railway restores that deployment's variables:
any production deployment before `b7c4ec34-dc77-47e5-acc4-ab8bbc34d235` restores
`DECKBUILDER_CLAIM_CODE` and can revert secrets/draining config (dead while user 1
is claimed, dangerous with an unclaimed restore). Prefer an owner-promoted
fix-forward SHA ([rollback](https://docs.railway.com/guides/roll-back-bad-deploy)).
Compare schemas first:

```sh
ROLLBACK_SHA='paste-the-verified-target-SHA'
curl --fail -sS https://deck-builder-production-00d7.up.railway.app/api/health
git show "${ROLLBACK_SHA}:packages/deck-builder/src/db.ts" | sed -nE 's/^export const SCHEMA_VERSION = ([0-9]+);/target schema: \1/p'
```

Code-only rollback requires equal schema versions (`assertOurs` rejects newer
schema; no down migrations). Redeploy prior good deployment (dashboard or
`railway redeploy --environment production --service deck-builder --yes`, not
`--from-source` for bad source) and recheck ID/health. `railway down` halts instance
keeping volume; never delete service, project, volume or bucket. A data rollback
(maintenance mode, pre-change backup, compatible code) loses later writes, which
must be reconciled; platform rollback never rewinds SQLite; don't casually force-reset
`release`.

**Never restore the pre-claim production snapshot.** `backups/deck-builder-2026-10-25.db`
resets user 1 to `auth_id NULL`. Its copy `archive/pre-claim-deck-builder-2026-10-25.db`
(73,711,616 bytes) has `restore_policy=do-not-restore`; both are quarantined
owner-only evidence. Choose a fresh post-claim snapshot, open read-only and verify
user 1's non-null `auth_id`, schema and deck/memory counts (check identity, not dates).

## Secret rotation and owner claim lifecycle

Secrets are sealed Railway variables fed on stdin from private files without a
trailing newline:

```sh
railway variable set DECKBUILDER_CLAIM_CODE --stdin --environment production --service deck-builder < ~/.config/deck-builder/claim-code
```

Owner bootstrap files: `~/.config/deck-builder/claim-code` and distinct
`claim-code-staging` (0600). Auth secrets differ per environment; Discord creds
share only by explicit owner choice with both redirects.

Owner claim: open `/signin`, paste into **Invite or owner claim code**, sign in with
Discord, confirm user 1 has non-null `auth_id`, admin role and expected roster.
After `owner_claimed`:

```sh
railway variable delete DECKBUILDER_CLAIM_CODE --environment production --service deck-builder
railway redeploy --environment production --service deck-builder --yes
```

Never reset `auth_id`, re-enable claims or reuse production's code in staging. A
staging restore of a claimed owner signs in with the same Discord identity under
staging's origin/secret (provider tokens are non-portable across secrets, so never copy staging credentials
back). For an
approved **staging-only** unclaimed restore, generate fresh ≥32-char
`claim-code-staging`, set sealed, redeploy, claim, delete variable and redeploy.
Never use this as a routine production step.

Rotation: personal tokens — create new, update client, verify `start_session`,
revoke old. Discord — set sealed secret in **both** environments and redeploy both.
`BETTER_AUTH_SECRET` — avoid (invalidates sessions/provider tokens); if required,
back up first and pipe an in-memory value to `railway variable set ... --stdin`.
Bucket — reset that environment's keys, set sealed, redeploy, verify a backup object.

## Move an instance or rehearse a bucket restore

Never touch the laptop's live `data/`; copy via `scripts/online-copy.mjs`, give
destination its own volume/origin/secrets (no copied tokens or `.env`), back up
destination, warn users, then enter maintenance mode (holds volume without opening
SQLite):

```sh
# Example destination: STAGING.
railway environment edit --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment staging --json <<'JSON'
{"services":{"94e7ffb1-12ce-4fd0-a8cc-afad081d9881":{"deploy":{"startCommand":"node -e 'require(\"node:http\").createServer((q,s)=>{s.writeHead(q.url===\"/api/health\"?200:503);s.end(\"maintenance\")}).listen(8787,\"0.0.0.0\")'"}}}}
JSON
```

Deploy branch, wait for that exact deployment's `SUCCESS` and confirm `/api/health` says `maintenance`
(never old-image rollback; inspect instances via `railway api` before SSH). Pull
from production **bucket** (never live file): back up as UID 1000, fetch (verifies
post-claim, never overwrites), upload and restore:

```sh
railway ssh --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment production --service deck-builder -- 'setpriv --reuid=node --regid=node --init-groups node src/cli.ts backup'
node packages/deck-builder/scripts/fetch-bucket-backup.mjs --out packages/deck-builder/.dev/restore/production-bucket-backup.db
railway volume --environment staging --service deck-builder files --volume staging-data upload packages/deck-builder/.dev/restore/production-bucket-backup.db /restore-production.db --json
railway ssh --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment staging --service deck-builder -- 'setpriv --reuid=node --regid=node --init-groups node src/cli.ts restore /data/restore-production.db'
```

Pass `--key backups/...` for a specific snapshot. Verify counts, owner IDs, schema
and `PRAGMA foreign_key_check` read-only. Restore normal start command, deploy,
verify health + UID 1000 in `/proc/1/status`. Restore as node so the database and
sidecars stay service-writable; if Node ever ran as root, repair ownership first.
Delete the uploaded restore file; a different origin needs provider redirects and
OAuth reconnects:

```sh
railway environment edit --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment staging --json <<'JSON'
{"services":{"94e7ffb1-12ce-4fd0-a8cc-afad081d9881":{"deploy":{"startCommand":"sh /usr/local/bin/deck-builder-entrypoint node ../multiverse/src/server.ts"}}}}
JSON
curl --fail https://deck-builder-staging.up.railway.app/api/health
```

## Server won't start: stale lock recovery

Locks hold `{pid, hostname, token}`. Startup, restore and CLI reclaim foreign-host,
dead-PID or own-reused-PID (incl. PID 1) locks; live same-host holders still refuse.
On crash loops: pause retries, enter maintenance container on the volume, inspect
lock metadata (never auth/token files), confirm no web/refresh/backup/restore
process is alive, take an online backup if possible, then remove
`/data/deck-builder.db.server-lock` and deploy compatible code. `meta['job:lock']`
keeps its 2h expiry.

## Authenticated smoke tests

Use owner's browser for sign-in/session/SSE. For CLI checks, create a labelled token
in hosted Settings → Agent connection, save to a mode 0600 file (e.g.
`~/.config/deck-builder/hosted-smoke-token`), read inside MCP process (never
argv/chat/logs/PRs), verify `start_session` principal/roster, then revoke token and
delete file. Never create/borrow sessions, call `internalAdapter.createSession`,
sign cookies with `BETTER_AUTH_SECRET` or add impersonation; there is no emergency admin credential CLI.

## Independent monthly backup copy (owner action)

Monthly after a production backup (buckets and volumes share a provider), from repo
root with logged-in Railway CLI:

```sh
node packages/deck-builder/scripts/fetch-bucket-backup.mjs
```

Writes `~/.local/share/deck-builder-offline/<YYYY-MM>/` (0700/0600), verifies
integrity + claimed owner, never deletes/overwrites. Store off-provider; keep six
monthly copies.

## Owner release promotion

Explicit owner action only (never agent task or dev side effect). Pick one reviewed
SHA after staging checks, schema/migration/content review, refresh/store checks and
owner session/SSE smoke. Immediately before promotion take a pre-promotion snapshot
(below), push that SHA to `release` (never push whatever `main` names), wait for
that exact deployment's `SUCCESS` (a build upload is not success), verify
health/schema, owner roster, jobs and backups. Protect `release` against unreviewed
updates, deletion and force pushes with owner bypass (or record plan limits).

### Pre-promotion online snapshot

From repo root, run `scripts/pre-promotion-snapshot.mjs` in production as UID 1000
(read-only SQLite, requires claimed user 1, uploads to unique `archive/pre-promotion/`
with overwrite protection, verifies size, deletes local copy). Keep printed key;
never promote after failure.

```sh
railway ssh --project 2c9c40a2-4b69-4d5e-a2c4-188a6f5894b8 --environment production --service deck-builder -- "setpriv --reuid=node --regid=node --init-groups node --input-type=module <<'JS'
$(cat packages/deck-builder/scripts/pre-promotion-snapshot.mjs)
JS"
```

### Archive retirement policy

Automatic jobs never list/delete `archive/`. Retain pre-change snapshots **≥30 days**
and while schema rollback remains possible. Before manual owner deletion of one
verified key (never wildcards), verify new schema/data, a newer restore drill and an
off-Railway copy, recording key and decision. Pre-claim quarantine keeps
**do-not-restore**. Doc maintenance never authorizes deleting archives, quarantined
snapshots, live DBs, credentials or backups.
