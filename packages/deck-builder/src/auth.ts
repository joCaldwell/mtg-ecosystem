import { createHash, randomBytes, randomUUID, timingSafeEqual } from "node:crypto";
import type { IncomingMessage, ServerResponse } from "node:http";
import type { BetterAuthOptions } from "better-auth";
import { fromNodeHeaders, toNodeHandler } from "better-auth/node";
import { APIError } from "better-auth/api";
import { createLocalJWKSet, jwtVerify, type JSONWebKeySet } from "jose";
import type { Database } from "./sqlite.ts";
import { requireUi, type Actor } from "./actor.ts";
import { databaseGate } from "./auth-database.ts";
import { authConfiguration, configureAuth, registerGeminiClient } from "./auth-config.ts";
import { withTransaction } from "./db.ts";
import { ServiceError } from "./errors.ts";
import { readRequestBody } from "./http-body.ts";
import { containsSlur, reservedHandle } from "./handles.ts";
import { accountKey, identityBanned, identityKey } from "./safety.ts";
import { consentIdentity, GEMINI_CLIENT_NAME, geminiRedirect } from "./oauth-policy.ts";
import { fetchClientMetadata } from "./cimd-transport.ts";
import { publicOrigin } from "./mode.ts";
import { logging } from "./logging.ts";

export const AGE_REQUIRED = "Confirm you are 13 or older to create an account";
const BANNED = "This account can't sign in here";
const digest = (s: string) => createHash("sha256").update(s).digest();
const equalCode = (a: string, b: string) => timingSafeEqual(digest(a), digest(b));
const cookieName = "deckbuilder_signup";
const intentFrom = (cookie = "") => cookie.split(";").map(x => x.trim()).find(x => x.startsWith(`${cookieName}=`))?.slice(cookieName.length + 1) ?? "";

/** Short-lived browser ticket; only hashes survive the provider redirect. */
export function beginSignup(db: Database, code: string, ageConfirmed: boolean, env = process.env, now = Date.now()): string {
  // §19.5: every new account confirms its holder is 13 or older before the provider redirect.
  if (ageConfirmed !== true) throw new ServiceError(AGE_REQUIRED, 400);
  if (code.length > 256) throw new ServiceError("Invalid invite or claim code", 403);
  let kind = "open";
  if (env.DECKBUILDER_CLAIM_CODE && equalCode(code, env.DECKBUILDER_CLAIM_CODE) && db.prepare("SELECT 1 FROM users WHERE id=1 AND auth_id IS NULL").get()) kind = "claim";
  else if (db.prepare("SELECT 1 FROM invites WHERE code=? AND used_by IS NULL").get(code)) kind = "invite";
  else if (env.DECKBUILDER_INVITES_REQUIRED !== "0") throw new ServiceError("A valid unused invite or owner claim code is required for a new account", 403);
  const ticket = randomBytes(32).toString("base64url");
  withTransaction(db, () => {
    db.prepare("DELETE FROM signup_intents WHERE expires_at<=?").run(now);
    db.prepare("INSERT INTO signup_intents VALUES(?,?,?,?)").run(digest(ticket).toString("hex"), kind, digest(code).toString("hex"), now + 600_000);
  });
  return ticket;
}

export function provisionIdentity(db: Database, identity: { id: string; name: string; signupHandle?: string }, ticket: string, env = process.env, now = Date.now()): { user_id: number; claimed: boolean } {
  return withTransaction(db, () => {
    const existing = db.prepare("SELECT id FROM users WHERE auth_id=? AND deleted_at IS NULL").get(identity.id) as { id: number } | undefined;
    if (existing) return { user_id: existing.id, claimed: false };
    const intent = db.prepare("DELETE FROM signup_intents WHERE id=? AND expires_at>? RETURNING kind,code_hash").get(digest(ticket).toString("hex"), now) as { kind: string; code_hash: string } | undefined;
    // Open sign-up still passed through beginSignup, so a missing ticket means no age confirmation.
    if (!intent) throw new ServiceError(env.DECKBUILDER_INVITES_REQUIRED === "0" ? AGE_REQUIRED : "Sign in again with a valid invite or owner claim code", 403);
    const claimed = intent.kind === "claim";
    if (claimed && (!env.DECKBUILDER_CLAIM_CODE || !equalCode(intent.code_hash, digest(env.DECKBUILDER_CLAIM_CODE).toString("hex")) || !db.prepare("SELECT 1 FROM users WHERE id=1 AND auth_id IS NULL").get())) throw new ServiceError("The owner claim code is no longer valid", 403);
    const invite = intent.kind === "invite" ? (db.prepare("SELECT code FROM invites WHERE used_by IS NULL").all() as { code: string }[]).find(x => equalCode(digest(x.code).toString("hex"), intent.code_hash)) : undefined;
    if (intent.kind === "invite" && !invite) throw new ServiceError("The invite has already been used", 403);
    if (intent.kind === "open" && env.DECKBUILDER_INVITES_REQUIRED !== "0") throw new ServiceError("An invite is required", 403);
    let base = (identity.signupHandle ?? identity.name).normalize("NFKD").toLowerCase().replace(/[^a-z0-9_-]/g, "").slice(0, 24);
    if (base.length < 3) base = base.padEnd(3,"_");
    // A provider name that is reserved or on the slur list never becomes a handle (§19.4).
    const refused = reservedHandle(base) || containsSlur(base);
    if (refused) base = "player";
    let handle = base, suffix = 1;
    while (db.prepare("SELECT 1 FROM users WHERE handle=? AND id!=?").get(handle, claimed ? 1 : -1)) {
      const tail = `_${suffix++}`; handle = base.slice(0, 24 - tail.length) + tail;
    }
    const pick = handle !== base || refused ? 1 : 0, given = identity.name.slice(0, 200);
    const name = given && !containsSlur(given) ? given : handle, age = new Date(now).toISOString();
    const id = claimed ? 1 : Number(db.prepare("INSERT INTO users(handle,display_name,auth_id,needs_handle,age_confirmed_at) VALUES(?,?,?,?,?)").run(handle, name, identity.id, pick, age).lastInsertRowid);
    if (claimed) db.prepare("UPDATE users SET handle=?,display_name=?,auth_id=?,needs_handle=?,age_confirmed_at=? WHERE id=1 AND auth_id IS NULL").run(handle, name, identity.id, pick, age);
    if (invite) db.prepare("UPDATE invites SET used_by=?,used_at=datetime('now') WHERE code=? AND used_by IS NULL").run(id, invite.code);
    return { user_id: id, claimed };
  });
}

export function createHostedAuth(db: Database, env = process.env, metadataFetch = fetchClientMetadata) {
  const origin = publicOrigin(env);
  if (!env.BETTER_AUTH_SECRET || env.BETTER_AUTH_SECRET.length < 32) throw new Error("Hosted mode requires BETTER_AUTH_SECRET (at least 32 characters)");
  if(env.DECKBUILDER_CLAIM_CODE!==undefined && env.DECKBUILDER_CLAIM_CODE.length<32)throw new Error("DECKBUILDER_CLAIM_CODE must contain at least 32 characters when set");
  if(!env.DECKBUILDER_OPERATOR_NAME?.trim() || !env.DECKBUILDER_CONTACT_EMAIL?.trim())throw new Error("Hosted mode requires DECKBUILDER_OPERATOR_NAME and DECKBUILDER_CONTACT_EMAIL");
  const options = authConfiguration(db, origin, env, metadataFetch);
  if (!Object.keys(options.socialProviders ?? {}).length) throw new Error("Hosted mode requires a configured Discord or Google provider");
  // v1.7.13 concepts/database.mdx: social creation runs in the native
  // adapter's transaction. Principal/invite writes BEFORE auth insertion
  // are synchronous and roll back with a failed provider account creation.
  const claims = new Set<string>();
  const databaseHooks: BetterAuthOptions["databaseHooks"] = { user: { create: {
    before: async (user, ctx) => {
      if (user.email && identityBanned(db, [identityKey("email", user.email)])) throw new APIError("FORBIDDEN", { message: BANNED });
      const id = randomUUID();
      try {
        if (provisionIdentity(db, { id, name: user.name, signupHandle: user.signupHandle as string | undefined }, intentFrom(ctx?.headers?.get("cookie") ?? ""), env).claimed) claims.add(id);
      } catch (e) { throw new APIError("FORBIDDEN", { message: e instanceof ServiceError ? e.message : "Account registration failed" }); }
      return { data: { ...user, id } };
    },
    after: async user => { if (claims.delete(user.id)) logging.event("owner_claimed", { user_id: 1, action: "Remove DECKBUILDER_CLAIM_CODE and redeploy" }); },
  } }, account: { create: { before: async account => {
    if (identityBanned(db, [accountKey(account.providerId, account.accountId)])) throw new APIError("FORBIDDEN", { message: BANNED });
  } } }, session: { create: { before: async session => {
    const user = db.prepare("SELECT standing FROM users WHERE auth_id=? AND deleted_at IS NULL").get(session.userId) as { standing: string } | undefined;
    if (!user) return false;
    if (user.standing === "banned") throw new APIError("FORBIDDEN", { message: BANNED });
  } } } };
  const auth = configureAuth({ ...options, databaseHooks }), ready = auth.$context;
  let publicKeys: { expires:number; keys:ReturnType<typeof createLocalJWKSet> } | undefined;
  let cleanupAfter=0;
  const nodeHandler = toNodeHandler({ handler: async (request:Request) => {
    const response=await auth.handler(request);
    // A registration race/expired intent is recoverable in the sign-in pop-up;
    // do not strand the browser on a JSON callback error from a DB hook.
    if(new URL(request.url).pathname.startsWith("/api/auth/callback/") && response.status>=400 && response.status<500) {
      let registration=false, banned=false, age=false;
      try {
        const error=await response.clone().json() as {message?:string};
        banned=error.message===BANNED; age=error.message===AGE_REQUIRED;
        registration=["Sign in again with a valid invite or owner claim code","The owner claim code is no longer valid","The invite has already been used","An invite is required"].includes(error.message ?? "");
      } catch { /* Provider/state failures need a fresh sign-in, not a new invite. */ }
      return Response.redirect(`${origin}/?error=${banned?"account_banned":age?"age_required":registration?"registration_failed":"provider_failed"}`,302);
    }
    return response;
  } });
  return {
    auth, origin, ready,
    legal: { operator_name:env.DECKBUILDER_OPERATOR_NAME.trim(),contact_email:env.DECKBUILDER_CONTACT_EMAIL.trim() },
    invitesRequired: env.DECKBUILDER_INVITES_REQUIRED!=="0",
    claimsEnabled: Boolean(env.DECKBUILDER_CLAIM_CODE),
    consentIdentity: (actor: Actor, query: string) => consentIdentity(db, actor, query, env.BETTER_AUTH_SECRET!),
    async createGeminiClient(actor: Actor, req: IncomingMessage, redirect: unknown) {
      requireUi(actor, "create Gemini credentials");
      const uri = typeof redirect === "string" ? redirect.trim() : "";
      if (!geminiRedirect(uri)) throw new ServiceError("Paste the redirect URI copied from Gemini.", 400);
      const { client_id, client_secret } = await registerGeminiClient(auth.api, fromNodeHeaders(req.headers), uri);
      if (!client_secret) throw new Error("Gemini client registration did not return a secret");
      return { client_id, client_secret };
    },
    async resolveUiActor(req: IncomingMessage): Promise<Actor | null> {
      const session = await auth.api.getSession({ headers: fromNodeHeaders(req.headers) });
      if (!session) return null;
      const user = db.prepare("SELECT id FROM users WHERE auth_id=? AND deleted_at IS NULL AND standing!='banned'").get(session.user.id) as { id: number } | undefined;
      return user ? { user_id: user.id, via: "ui", label: "ui" } : null;
    },
    signup(_req: IncomingMessage, res: ServerResponse, code: string, ageConfirmed: boolean) {
      const ticket = beginSignup(db, code, ageConfirmed, env);
      res.setHeader("Set-Cookie", `${cookieName}=${ticket}; HttpOnly; SameSite=Lax; Path=/; Max-Age=600${origin.startsWith("https:") ? "; Secure" : ""}`);
    },
    async handle(req: IncomingMessage, res: ServerResponse) {
      await ready;
      if(Date.now()>=cleanupAfter)await databaseGate(db).run(()=>{
        cleanupAfter=Date.now()+3_600_000;
        // Native and manual registrations without grants expire after a day.
        db.prepare(`DELETE FROM oauthClient WHERE clientDiscoveryId IS NULL
          AND createdAt < ?
          AND NOT EXISTS(SELECT 1 FROM oauthConsent WHERE clientId=oauthClient.clientId)
          AND NOT EXISTS(SELECT 1 FROM oauthRefreshToken WHERE clientId=oauthClient.clientId)
          AND NOT EXISTS(SELECT 1 FROM oauthAccessToken WHERE clientId=oauthClient.clientId)`).run(Date.now()-86_400_000);
      });
      // better-call@1.4.4's Node bridge explicitly supports a consumed .body
      // string. Keep OAuth form bytes intact; no duplicate-key reserialization.
      // https://github.com/better-auth/better-call/blob/v1.4.4/src/adapters/node/request.ts
      if(!["GET","HEAD"].includes(req.method ?? "GET")) (req as IncomingMessage & {body:string}).body=(await readRequestBody(req)).toString("utf8");
      // The Node bridge itself reads x-forwarded-proto. Give it only our fixed,
      // validated issuer; user headers never influence URL construction here.
      req.headers.host=new URL(origin).host;
      req.headers["x-forwarded-proto"]=new URL(origin).protocol.slice(0,-1);
      return nodeHandler(req, res);
    },
    async verifyAccessToken(token: string): Promise<Actor | null> {
      try {
        // https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization
        // Validate public JWKS, issuer, expiry and exact RFC 8707 audience.
        // Read our own JWKS through the handler; no proxy-derived network URL.
        if(!publicKeys || publicKeys.expires<=Date.now()){
          const jwks=await auth.handler(new Request(`${origin}/api/auth/jwks`));
          publicKeys={expires:Date.now()+30_000,keys:createLocalJWKSet(await jwks.json() as JSONWebKeySet)};
        }
        const { payload } = await jwtVerify(token, publicKeys.keys, {
          algorithms:["EdDSA"],
          issuer: `${origin}/api/auth`, audience: `${origin}/mcp`, requiredClaims: ["exp", "sub", "iat"], typ: "at+jwt",
        });
        if (payload.aud !== `${origin}/mcp`) return null;
        if (payload.cnf !== undefined) return null; // Bearer door never downgrades a DPoP-bound token.
        if (typeof payload.client_id !== "string" || typeof payload.scope !== "string" || !payload.scope.split(" ").includes("deck-builder")) return null;
        const user = db.prepare("SELECT id FROM users WHERE auth_id=? AND deleted_at IS NULL AND standing!='banned'").get(payload.sub!) as { id: number } | undefined;
        const client = db.prepare(`SELECT name FROM oauthClient WHERE clientId=? AND (disabled IS NULL OR disabled=0)
          AND (name IS NOT ? OR clientDiscoveryId IS NOT NULL OR applicationType IS NOT 'web' OR userId=?)`)
          .get(payload.client_id, GEMINI_CLIENT_NAME, payload.sub!) as { name: string | null } | undefined;
        const consent = db.prepare('SELECT scopes FROM oauthConsent WHERE clientId=? AND userId=?').get(payload.client_id, payload.sub!) as { scopes: string } | undefined;
        const cutoff=user?db.prepare("SELECT value FROM user_settings WHERE user_id=? AND key=?").get(user.id,"oauth:revoked:"+payload.client_id) as {value:string}|undefined:undefined;
        if(cutoff && payload.iat!<=Number(cutoff.value))return null;
        if (!user || !client || !consent || !(JSON.parse(consent.scopes) as string[]).includes("deck-builder")) return null;
        const label = (client.name ?? "OAuth client").replace(/[^\w .@-]/g, "").slice(0, 80) || "OAuth client";
        db.prepare("INSERT INTO oauth_usage(user_id,client_id,label) VALUES(?,?,?) ON CONFLICT(user_id,client_id) DO UPDATE SET label=excluded.label,last_used_at=datetime('now')").run(user.id, payload.client_id, label);
        return { user_id: user.id, via: "agent", label, oauth_client_id: payload.client_id };
      } catch { return null; }
    },
  };
}
export type HostedAuth = ReturnType<typeof createHostedAuth>;
