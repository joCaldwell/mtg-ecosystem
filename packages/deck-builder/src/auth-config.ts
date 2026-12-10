// Pinned docs: https://github.com/better-auth/better-auth/blob/v1.7.13/docs/content/docs/plugins/mcp.mdx
// and adapters/sqlite.mdx. The native driver shares our connection; schema is
// generated offline and applied ONLY by db.ts, never by Better Auth at runtime.
import { AsyncLocalStorage } from "node:async_hooks";
import { betterAuth, type Auth, type BetterAuthOptions } from "better-auth";
import { createAuthMiddleware, APIError } from "better-auth/api";
import { authDialect, databaseGate } from "./auth-database.ts";
import { GEMINI_CLIENT_NAME, geminiRedirect, nativeRedirect } from "./oauth-policy.ts";
import { jwt } from "better-auth/plugins";
import { mcp } from "@better-auth/mcp";
import { cimd } from "@better-auth/cimd";
import { fetchClientMetadata } from "./cimd-transport.ts";
import type { Database } from "./sqlite.ts";

const geminiRegistration = new AsyncLocalStorage<boolean>();

export function authConfiguration(db: Database, origin: string, env = process.env, metadataFetch = fetchClientMetadata) {
  return {
    database: { dialect: authDialect(db), type: "sqlite", transaction: true },
    baseURL: `${origin}/api/auth`,
    secret: env.BETTER_AUTH_SECRET,
    trustedOrigins: [origin],
    socialProviders: {
      ...(env.DISCORD_CLIENT_ID && env.DISCORD_CLIENT_SECRET ? {
        discord: { clientId: env.DISCORD_CLIENT_ID, clientSecret: env.DISCORD_CLIENT_SECRET, mapProfileToUser: p => ({ signupHandle: p.username }) },
      } : {}),
      ...(env.GOOGLE_CLIENT_ID && env.GOOGLE_CLIENT_SECRET ? {
        google: { clientId: env.GOOGLE_CLIENT_ID, clientSecret: env.GOOGLE_CLIENT_SECRET },
      } : {}),
    },
    user: { additionalFields: { signupHandle: { type: "string", required: false, input: false } } },
    account: { accountLinking: { enabled: false }, encryptOAuthTokens: true },
    session: { cookieCache: { enabled: false } },
    // Only our consent-bound OAuth access tokens may authorize MCP. Disable
    // the JWT plugin's generic session-token endpoint and BA's own deletion.
    disabledPaths: ["/token", "/delete-user", "/update-user", "/link-social", "/list-accounts", "/unlink-account", "/list-sessions", "/get-session", "/revoke-session", "/revoke-sessions", "/revoke-other-sessions", "/get-access-token", "/refresh-token", "/account-info", "/oauth2/delete-consent", "/oauth2/update-consent"],
    advanced: {
      useSecureCookies: origin.startsWith("https:"),
      defaultCookieAttributes: { httpOnly: true, sameSite: "lax", secure: origin.startsWith("https:") },
      // The app checks the trusted ingress itself. Never let a forwarded header
      // select Better Auth's base URL or bypass our IP policy.
      ipAddress: { ipAddressHeaders: [] },
    },
    logger: { disabled: true }, // never log provider responses or credentials
    hooks: { before: createAuthMiddleware(async ctx => {
      const params=ctx.method === "GET" ? ctx.query : ctx.body;
      if (ctx.path === "/oauth2/authorize" && typeof params?.client_id === "string" && !params.client_id.startsWith("https://")) {
        const id = params.client_id;
        const uri = String(params.redirect_uri ?? "");
        if (nativeRedirect(uri)) return;
        const registeredGemini = geminiRedirect(uri) && await databaseGate(db).run(() => db.prepare(`SELECT 1 FROM oauthClient
          WHERE clientId=? AND name=? AND clientDiscoveryId IS NULL AND userId IS NOT NULL
          AND applicationType='web' AND redirectUris=?`).get(id, GEMINI_CLIENT_NAME, JSON.stringify([uri])));
        if (!registeredGemini) {
          throw new APIError("BAD_REQUEST", { error: "invalid_client_metadata", error_description: "Unverified web clients must use CIMD." });
        }
      }
      if (ctx.path === "/oauth2/register" && (!Array.isArray(ctx.body?.redirect_uris) || !ctx.body.redirect_uris.length || !ctx.body.redirect_uris.every((uri:unknown) => typeof uri === "string" && nativeRedirect(uri))))
        throw new APIError("BAD_REQUEST", { error: "invalid_client_metadata", error_description: "DCR permits only loopback HTTP or native-app redirects. Web clients must use CIMD." });
    }) },
    rateLimit: { enabled: false }, // app-owned, single-instance limits in ratelimit.ts
    plugins: [jwt(), mcp({
      resource: `${origin}/mcp`, loginPage: "/", consentPage: "/consent",
      scopes: ["deck-builder", "offline_access"],
      grantTypes: ["authorization_code", "refresh_token"],
      allowDynamicClientRegistration: true, allowUnauthenticatedClientRegistration: true,
      clientRegistrationDefaultApplicationType: "infer",
      clientRegistrationRequirePKCE: true,
      refreshTokenReuseInterval: 5,
      clientPrivileges: ({ action }) => action === "create" && geminiRegistration.getStore() === true,
    }), cimd({ fetchClientMetadataResource: metadataFetch, metadataProfile: "mcp-2026-07-28" })],
  } satisfies BetterAuthOptions;
}
// Retain inference for the application, while the schema CLI reads the same configuration.
export function configureAuth<T extends BetterAuthOptions>(options: T) { return betterAuth(options); }

// https://github.com/better-auth/better-auth/blob/v1.7.13/docs/content/docs/plugins/oauth-provider.mdx
type GeminiAuthApi = Pick<Auth<ReturnType<typeof authConfiguration>>["api"], "adminCreateOAuthClient">;
export function registerGeminiClient(api: GeminiAuthApi, headers: Headers, redirectUri: string) {
  return geminiRegistration.run(true, () => api.adminCreateOAuthClient({ headers, body: {
    client_name: GEMINI_CLIENT_NAME,
    redirect_uris: [redirectUri],
    application_type: "web",
    token_endpoint_auth_method: "client_secret_post",
    grant_types: ["authorization_code", "refresh_token"],
    scope: "deck-builder offline_access",
    require_pkce: true,
  } }));
}
