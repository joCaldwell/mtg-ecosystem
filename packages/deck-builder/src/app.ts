import { addCard, patchCard, removeCard } from "./deck/card-edit.ts";
import { guestDeck } from "./guest.ts";
import { saveDeckLayout } from "./folders.ts";
import { applicationPorts, SERVER_RELAY_PATH, type ApplicationExtension, type ApplicationFactory } from "./application.ts";
import { approvePairing, createPairing, listServers, pairingDetails, pairingPending, pairingState, removeServer, renameServer, verifyServerKey } from "./servers.ts";
import type { Duplex } from "node:stream";
import { executeCommand } from "./commands.ts";
import { commandResources, type Change } from "./changes.ts";
export type { Change } from "./changes.ts";
import { agentConnections } from "./agent-status.ts";
import { visitBackdrop } from "./art.ts";
import { createDemo } from "./demo.ts";
import { changeSleeves } from "./sleeves.ts";
import { uiPreferences, setSidebarCollapsed, saveTableLook } from "./preferences.ts";
// The app's one HTTP server (contract §10.1): the UI, its JSON API, the live
// event stream, and the agent endpoint, all in the process that owns the
// database. Every request resolves a principal and both doors call the same
// actor-scoped capability layer.

import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import { existsSync, readFileSync, statSync } from "node:fs";
import { extname, join, resolve, sep } from "node:path";
import { brotliCompressSync, constants as zlib, gzipSync } from "node:zlib";
import type { Database } from "./sqlite.ts";
import { type Actor, PermissionError, requireAdmin, requireDeckOwner } from "./actor.ts";
import { handleLobby, lobbyPort, type LobbyPresence } from "./lobbies.ts";
import { LOBBY_ROUTES, routePattern, type TogetherRoute } from "./together.ts";
import { commentInbox, deckComments, deleteComment, markCommentsSeen, postComment, setCommentsOff } from "./comments.ts";
import { readRequestBody } from "./http-body.ts";
import { databaseGate } from "./auth-database.ts";
import { consentHtml, consentScript } from "./consent.ts";
import { createHostedAuth, type HostedAuth } from "./auth.ts";
import { accountInfo, chooseHandle, createInvite, adminInfo, exportAccount, deleteAccount, connectedClients, disconnectClient } from "./accounts.ts";
import { createRateLimiter, LIMITS, RateLimitError } from "./ratelimit.ts";
import { ActionLimitError, blockUser, listBlocked, moderate, moderationQueue, relations, report, requireWritable, spendAction, unblockUser } from "./safety.ts";
import { clientIp, ipBucket, securityHeaders } from "./mode.ts";
import { allowedRequest, getMode, localActor, publicOrigin, type Mode } from "./mode.ts";
import { createToken, listTokens, revokeToken } from "./tokens.ts";
import { activityPage, latestActivity } from "./activity.ts";
import { cardsNamed, suggestNames } from "./cards.ts";
import { PKG_ROOT, SCHEMA_VERSION, withTransaction } from "./db.ts";
import { withReadContext } from "./read-context.ts";
import { AppError, ServiceError } from "./errors.ts";
import { getFocus, setFocus } from "./focus.ts";
import { removeEngine, setEngine, updateBrief } from "./deck/brief.ts";
import { compareDecks, forkDeck } from "./deck/fork.ts";
import { applyImport, exportDeck, exportPublicDeck, previewImport, readImportChoices } from "./deck/interop.ts";
import { ownershipEvidence } from "./deck/sourcing.ts";
import { cardHistory, hideLogEntry, listLog, unreviewedCount } from "./deck/log.ts";
import { applyChanges, undo } from "./deck/membership.ts";
import { knownTokens, tokenPrintings } from "./deck/tokens.ts";
import { deckBrackets, getPower, setPowerTarget, recordPowerAssessment } from "./deck/power.ts";
import {
  applyReview,
  listProposals,
  pendingItemIds,
  suggestChanges,
  undoReview,
} from "./deck/proposals.ts";
import {
  createDeck,
  createSlot,
  createTag,
  deleteDeck,
  deleteSlot,
  deleteTag,
  listDecks,
  renameDeck,
  requireDeck,
  requireViewableDeck,
  renameTag,
  setDeckCategory,
  setDeckCover,
  setDeckParent,
  updateSlot,
  requireFormat,
} from "./deck/service.ts";
import { getProfile, getDocumentEdit, listDocumentEdits, ruleDocumentEdit, setProfile } from "./documents.ts";
import { MCP_PATH, createAgentEndpoint } from "./mcp/http.ts";
import {
  getBudgets,
  getMemory,
  listMemories,
  loadScope,
  memoriesForCards,
  remember,
  reviseMemory,
  setBudgets,
} from "./memory.ts";
import { listPrintings } from "./printings.ts";
import { priceStatus, priceResolver, getPriceSource, setPriceSource } from "./prices.ts";
import type { Jobs } from "./jobs.ts";
import { MAX_RESULTS, SEARCH_SORTS, SearchError, search } from "./search/index.ts";
import { deckState, publicDeckState } from "./state.ts";
import { listPublicDecks, recordView, type PublicDeckSort } from "./discover.ts";
import { setPublishDecisions, setVisibility } from "./sharing.ts";
import { createArtPrintings, publicProfile, updateProfile } from "./profiles.ts";
import { answerInvite, createLink, createPlaygroup, createPost, deletePost, inviteByHandle, joinByLink, leavePlaygroup, linkExists, markMentionsSeen,
  myPlaygroups, playgroupInbox, playgroupPage, previewLink, removeMember, updatePlaygroup } from "./playgroups.ts";
import { linkPreview, withPreview } from "./preview.ts";
import { readPlaytest, startPlaytest, changePlaytest, savePlaytestUi, saveObservation, tokenSource } from "./playtest/service.ts";
import { logging } from "./logging.ts";
import { CARD_IMAGE_ROUTE, imagePath } from "./image-source.ts";
import { createCardImages, type CardImageOptions } from "./card-images.ts";

export const APP_VERSION = "2.0.0";
const WEB_DIST = join(PKG_ROOT, "web", "dist");

export interface AppOptions {
  application?: ApplicationFactory;
  mode?: Mode;
  auth?: HostedAuth;
  /** Optional request-to-Actor override; production uses the hosted session resolver. */
  resolveUiActor?: (req: IncomingMessage, mode: Mode) => Actor | null | Promise<Actor | null>;
  /** The port the server listens on, for the connection details shown in Settings. */
  port?: number;
  jobs?: Jobs;
  /** Testable static root; production uses the Vite output. */
  webDist?: string;
  /** The product's page surface; other extensionless paths get the app with a 404 status. */
  isApplicationPath?: (pathname: string) => boolean;
  /** Testable upstream fetch and cache bound for own-origin card images. */
  cardImages?: CardImageOptions;
  /** Testable Scryfall fetch for profile art printings. */
  scryfallFetch?: (input: string, init: RequestInit) => Promise<Response>;
}

type Handler = (actor: Actor, params: string[], body: any, url: URL, req: IncomingMessage) => unknown | Promise<unknown>;
/** A route anyone may call, signed in or not (contract §18.6); the capability takes the nullable viewer. */
type PublicHandler = (viewer: Actor | null, params: string[], body: any, url: URL, req: IncomingMessage) => unknown | Promise<unknown>;

/** The session seam preserves implicit user 1 in the local product. */
/** A self-hosted server's key, only from the Authorization header. */
function hostKey(req: IncomingMessage): string | undefined {
  return /^Bearer (mvh_[A-Za-z0-9_-]{43})$/.exec(req.headers.authorization ?? "")?.[1];
}

export function resolveUiActor(req: IncomingMessage, mode: Mode, auth?: HostedAuth): Actor | null | Promise<Actor | null> {
  return mode === "local" ? localActor() : auth?.resolveUiActor(req) ?? null;
}


/** Reject invalid numeric input before it reaches SQLite or arithmetic. */
/** A memory page's keyset cursor: the previous page's last revised_at and id, together. */
function memoryCursor(q: URLSearchParams): { revised_at: string; id: number } | undefined {
  if (!q.has("before_id") && !q.has("before_revised_at")) return undefined;
  const revised = q.get("before_revised_at") ?? "";
  if (!/^\d{4}-\d{2}-\d{2}[ T]\d{2}:\d{2}:\d{2}/.test(revised)) throw new ServiceError("before_revised_at must be the last memory's revised_at");
  return { revised_at: revised, id: num(q.get("before_id"), "before_id", 1) };
}

function num(value: unknown, name = "number", min = 0): number {
  if ((typeof value !== "number" && typeof value !== "string") || String(value).trim() === "")
    throw new ServiceError(`${name} must be an integer`);
  const n = Number(value);
  if (!Number.isSafeInteger(n) || n < min) throw new ServiceError(`${name} must be an integer >= ${min}`);
  return n;
}

function validateNumbers(body: Record<string, any>) {
  for (const key of ["quantity", "side", "slot_id", "deck_id", "parent_id", "target_min", "target_max", "expected_revision", "expected_edit_version"])
    if (body[key] != null) body[key] = num(body[key], key);
  for (const key of ["tag_ids", "secondary_slot_ids"])
    if (body[key] !== undefined) {
      if (!Array.isArray(body[key])) throw new ServiceError(`${key} must be an array of integers`);
      body[key] = body[key].map((v: unknown) => num(v, key, 1));
    }
}

// A whole playtest table is mostly undo frames that differ by a card or two.
// Brotli (RFC 7932) with a window spanning several frames shrinks one about
// 200-fold in milliseconds; gzip's 32 KiB window (RFC 1951) sees too little
// of it. Only playtest answers are compressed, and only for a client that
// accepts the coding (RFC 9110 §12.5.3).
const PLAYTEST_PATH = /^\/api\/decks\/\d+\/playtest(?:\/|$)/;
const PLAYTEST_WRITE = /^\/api\/decks\/\d+\/playtest\/(?:actions|ui)$/;
const GAME_NATIVE = /^\/api\/games\/[a-f0-9]{32}\/native\//;
/** What a suspended account may still write (§19.6): leave, cut off its
 * agents and servers, block people, leave a playgroup, mark mentions and
 * comments read, delete comments, report focus, make a deck private and turn its comments off. */
const SUSPENDED_WRITES = /^(?:DELETE \/api\/(?:account|account\/oauth|settings\/tokens\/\d+|servers\/[a-f0-9]{32}|blocks\/[a-z0-9_-]+)|POST \/api\/(?:blocks|playgroups\/\d+\/leave|(?:lobbies|games)\/[a-f0-9]{32}\/leave|playgroups\/mentions\/seen|comments\/seen)|DELETE \/api\/comments\/\d+|(?:PUT|POST) \/api\/focus)$/;
function stillWritable(method: string, path: string, body: Record<string, unknown>): boolean {
  if (SUSPENDED_WRITES.test(`${method} ${path}`)) return true;
  if (method === "PATCH" && /^\/api\/public\/decks\/[0-9A-Za-z]+\/comments$/.test(path)) return body.off === true;
  return method === "PATCH" && /^\/api\/decks\/\d+\/sharing$/.test(path) && body.visibility === "private" && Object.keys(body).every(k => k === "visibility" || k === "expected_revision");
}
function acceptedEncodings(req: IncomingMessage): Array<"br" | "gzip"> {
  const weights = new Map<string, number>();
  for (const part of String(req.headers["accept-encoding"] ?? "").split(",")) {
    const [coding, ...params] = part.trim().toLowerCase().split(";");
    if (!coding) continue;
    const raw = params.map(p => p.trim().match(/^q=([\d.]+)$/)?.[1]).find(v => v !== undefined);
    const q = raw === undefined ? 1 : Number(raw);
    if (!Number.isNaN(q)) weights.set(coding, q);
  }
  const weight = (coding: "br" | "gzip") => weights.has(coding) ? weights.get(coding)! : (weights.get("*") ?? 0);
  const br = weight("br"), gzip = weight("gzip");
  if (br > 0 && gzip > 0) return br >= gzip ? ["br", "gzip"] : ["gzip", "br"];
  if (br > 0) return ["br"];
  if (gzip > 0) return ["gzip"];
  return [];
}
function compressed(req: IncomingMessage, body: string, preferBrotli: boolean): { encoding: "br" | "gzip"; data: Buffer } | null {
  if (body.length < 1024) return null;
  const accepted = acceptedEncodings(req);
  if (!accepted.length) return null;
  // Playtest payloads are repeated undo frames where Brotli's wide window
  // compresses ~200x; regular JSON API responses compress ~6-8x with fast gzip
  // in sub-millisecond CPU time.
  const encoding = preferBrotli ? accepted[0] : (accepted.includes("gzip") ? "gzip" : accepted[0]);
  if (encoding === "br") return { encoding: "br", data: brotliCompressSync(body, { params: {
    [zlib.BROTLI_PARAM_QUALITY]: preferBrotli ? 5 : 4,
    ...(preferBrotli ? { [zlib.BROTLI_PARAM_LGWIN]: 22 } : {}),
    [zlib.BROTLI_PARAM_SIZE_HINT]: Buffer.byteLength(body) } }) };
  return { encoding: "gzip", data: gzipSync(body, { level: 3 }) };
}

export function createApp(db: Database, opts: AppOptions = {}) {
  const mode = opts.mode ?? getMode();
  const auth = mode === "hosted" ? opts.auth ?? (process.env.BETTER_AUTH_SECRET ? createHostedAuth(db) : undefined) : undefined;
  const rateLimit = createRateLimiter();
  const artPrintings = createArtPrintings(opts.scryfallFetch);
  const resolveActor = opts.resolveUiActor ?? ((req:IncomingMessage, requestMode:Mode) => resolveUiActor(req,requestMode,auth));
  const routes: Array<{ method: string; pattern: RegExp; handler: PublicHandler; mutates: boolean; anonymous: boolean }> = [];
  const route = (method: string, pattern: RegExp, handler: Handler) =>
    routes.push({ method, pattern, handler: handler as PublicHandler, mutates: method !== "GET" && !pattern.source.includes("preview"), anonymous: false });
  const publicRoute = (pattern: RegExp, handler: PublicHandler) =>
    routes.push({ method: "GET", pattern, handler, mutates: false, anonymous: true });

  // ---------- live updates (contract §11) ----------
  // The stream says only "something changed"; the page refetches what it is
  // showing. A proposal made in a terminal appears without a reload.
  const listeners = new Map<number, Set<ServerResponse>>();
  const notify = (userId: number, change: Change) => {
    for (const res of listeners.get(userId) ?? []) res.write(`data: ${JSON.stringify(change)}\n\n`);
  };
  const lobbyPresence: LobbyPresence = new Map();
  const lobbyChanged = (user: number) => notify(user, { kind: "lobbies", resources: ["lobbies"] });
  const application: ApplicationExtension | undefined = opts.application?.({ ...applicationPorts(db), lobbies: lobbyPort(db, lobbyChanged, () => application?.tables) });
  const notifyAll = (change: Change) => { for (const id of listeners.keys()) notify(id, change); };
  const agents = createAgentEndpoint(db, { mode, version: APP_VERSION, onChange: notify, verifyOAuth: auth?.verifyAccessToken, rateLimit, withDatabase: work => withDatabase(work) });

  // Envelope rule: a response carrying a domain composite names it — `state`,
  // `profile`, `memories` — and never spreads it at top level, so one
  // client-side applier can route every response.
  const state = (actor: Actor, id: number) => deckState(db, actor, id);

  if (mode === "hosted") {
    if (auth) route("POST", /^\/api\/settings\/gemini-client$/, (actor, _p, body, _url, req) => auth.createGeminiClient(actor, req, body.redirect_uri));
    route("DELETE", /^\/api\/account\/oauth$/, (actor,_p,body) => disconnectClient(db,actor,String(body.client_id ?? "")));
    route("GET", /^\/api\/account$/, actor => accountInfo(db, actor));
    route("PATCH", /^\/api\/account\/handle$/, (actor,_p,body) => chooseHandle(db,actor,String(body.handle ?? "")));
    // Profile art must be a printing the lookup below offered; saving reads only its cache.
    route("PATCH", /^\/api\/account\/profile$/, (actor,_p,body) => updateProfile(db,actor,body,id => artPrintings.cached(actor.user_id, id)));
    route("GET", /^\/api\/account\/export$/, actor => exportAccount(db,actor,application?.tables?.game));
    route("DELETE", /^\/api\/account$/, (actor,_p,body) => {
      deleteAccount(db,actor,String(body.handle ?? ""));
      for (const stream of listeners.get(actor.user_id) ?? []) stream.end();
      listeners.delete(actor.user_id);
      return { ok: true };
    });
    route("GET", /^\/api\/admin$/, actor => ({ ...adminInfo(db,actor), jobs: opts.jobs?.status() ?? null }));
    route("POST", /^\/api\/admin\/invites$/, actor => createInvite(db,actor));
    route("POST", /^\/api\/admin\/jobs$/, (actor,_p,body) => {
      adminInfo(db,actor);
      if (!["backup","refresh"].includes(body.job)) throw new ServiceError("Unknown job");
      if (!opts.jobs) throw new ServiceError("Background jobs are not configured",503);
      opts.jobs.enqueue(body.job); return { ok:true };
    });
    // ---------- community safety (contract §19); UI only, no MCP tool ----------
    route("GET", /^\/api\/blocks$/, actor => ({ blocked: listBlocked(db, actor) }));
    route("POST", /^\/api\/blocks$/, (actor,_p,body) => blockUser(db, actor, String(body.handle ?? "")));
    route("DELETE", /^\/api\/blocks\/([a-z0-9_-]+)$/, (actor,[handle]) => unblockUser(db, actor, handle));
    route("GET", /^\/api\/relations$/, (actor,_p,_b,url) => relations(db, actor, { slug: url.searchParams.get("slug"), handle: url.searchParams.get("handle") }));
    route("POST", /^\/api\/reports$/, (actor,_p,body) => report(db, actor, body));
    route("GET", /^\/api\/admin\/reports$/, actor => moderationQueue(db, actor));
    route("POST", /^\/api\/admin\/reports\/(\d+)$/, (actor,[id],body) => moderate(db, actor, num(id), body.action, String(body.reason ?? "")));
  }
  // Hourly caps on making and sharing decks (§19.5); local mode has one person.
  const spend = (actor: Actor, kind: "deck" | "publish") => { if (mode === "hosted") spendAction(db, actor, kind); };

  // ---------- playgroups (contract §18.8, §19); UI only, no MCP tool ----------
  // The other members' open pages refetch; the actor's own is told by the dispatcher.
  const tell = (ids: Array<number | null>) => { for (const id of ids) if (id !== null) notify(id, { kind: "playgroups", resources: ["playgroups", "inbox"] }); };
  // A guessed invite code costs the guesser's budget, like signup invite codes.
  const guessed = (code: unknown, req: IncomingMessage) => { if (mode === "hosted" && !linkExists(db, code)) rateLimit("claim", clientIp(req)); };
  route("GET", /^\/api\/playgroups$/, actor => myPlaygroups(db, actor));
  route("POST", /^\/api\/playgroups$/, (actor, _p, body) => createPlaygroup(db, actor, body));
  route("GET", /^\/api\/playgroups\/(\d+)$/, (actor, [id]) => playgroupPage(db, actor, num(id), userId => listeners.has(userId)));
  route("PATCH", /^\/api\/playgroups\/(\d+)$/, (actor, [id], body) => (tell(updatePlaygroup(db, actor, num(id), body).members), { ok: true }));
  route("POST", /^\/api\/playgroups\/(\d+)\/leave$/, (actor, [id]) => (tell(leavePlaygroup(db, actor, num(id)).members), { ok: true }));
  route("DELETE", /^\/api\/playgroups\/(\d+)\/members\/([a-z0-9_-]+)$/i, (actor, [id, handle]) => (tell(removeMember(db, actor, num(id), handle).members), { ok: true }));
  route("POST", /^\/api\/playgroups\/(\d+)\/links$/, (actor, [id], body) => createLink(db, actor, num(id), body));
  route("POST", /^\/api\/playgroups\/(\d+)\/invites$/, (actor, [id], body) => {
    const { notify: invitee } = inviteByHandle(db, actor, num(id), String(body.handle ?? ""));
    tell([invitee]);
    return { invited: true };
  });
  route("POST", /^\/api\/playgroups\/invites\/(\d+)$/, (actor, [id], body) => {
    const { playgroup_id, members } = answerInvite(db, actor, num(id), body.join === true);
    tell(members);
    return { playgroup_id };
  });
  route("POST", /^\/api\/playgroups\/join$/, (actor, _p, body, _u, req) => {
    guessed(body.code, req);
    const { playgroup_id, members } = joinByLink(db, actor, String(body.code ?? ""));
    tell(members);
    return { playgroup_id };
  });
  route("POST", /^\/api\/playgroups\/(\d+)\/posts$/, (actor, [id], body) => {
    const { id: post, members } = createPost(db, actor, num(id), body.body);
    tell(members);
    return { id: post };
  });
  route("DELETE", /^\/api\/playgroups\/posts\/(\d+)$/, (actor, [id]) => (tell(deletePost(db, actor, num(id)).members), { ok: true }));
  route("POST", /^\/api\/playgroups\/mentions\/seen$/, (actor, _p, body) => markMentionsSeen(db, actor, body));
  // ---------- playing with friends (contract §18.9); UI only, no MCP tool ----------
  for (const [name, { method, path }] of Object.entries(LOBBY_ROUTES) as [keyof typeof LOBBY_ROUTES, TogetherRoute][]) {
    const handler: PublicHandler = (actor, [id], body, _url, req) => handleLobby(db, name, actor, id, body, {
      tables: application?.tables, seen: lobbyPresence, notify: lobbyChanged,
      guessed: () => { if (mode === "hosted") rateLimit("claim", clientIp(req)); },
    });
    if (name === "preview") publicRoute(routePattern(path), handler);
    else route(method, routePattern(path), handler);
  }
  // ---------- deck comments and suggestions (contract §19.1, §19.3); UI only, no MCP tool ----------
  // Told: the deck's owner and people mentioned (their Inbox), and fellow members whose feed shows it.
  const told = (inboxes: number[], feeds: number[]) => {
    for (const id of new Set([...inboxes, ...feeds])) notify(id, { kind: "comments", resources: ["comments", "inbox", "playgroups"] });
  };
  publicRoute(/^\/api\/public\/decks\/([0-9A-Za-z]+)\/comments$/, (viewer, [slug]) => {
    if (viewer?.via === "agent") throw new PermissionError("Comments are read in the app");
    return deckComments(db, viewer, slug);
  });
  route("POST", /^\/api\/public\/decks\/([0-9A-Za-z]+)\/comments$/, (actor, [slug], body) => {
    const { id, notify: inboxes, feed } = postComment(db, actor, slug, body.body);
    told(inboxes, feed);
    return { id };
  });
  route("PATCH", /^\/api\/public\/decks\/([0-9A-Za-z]+)\/comments$/, (actor, [slug], body) => setCommentsOff(db, actor, slug, body.off));
  route("DELETE", /^\/api\/comments\/(\d+)$/, (actor, [id]) => deleteComment(db, actor, num(id)));
  route("POST", /^\/api\/comments\/seen$/, (actor, _p, body) => markCommentsSeen(db, actor, body));
  route("POST", /^\/api\/public\/decks\/([0-9A-Za-z]+)\/suggestions$/, (actor, [slug], body) => {
    const { id, owner, deck_id } = suggestChanges(db, actor, slug, body);
    if (id != null) notify(owner, { kind: "proposal", deck_id, resources: ["deck", "decks", "inbox"] });
    return { ok: true };
  });
  // The join page (§18.6): signed out too.
  publicRoute(/^\/api\/public\/playgroup-links\/([0-9A-Za-z]+)$/, (viewer, [code], _b, _u, req) => (guessed(code, req), previewLink(db, viewer, code)));

  // ---------- decks ----------
  route("GET", /^\/api\/health$/, (actor) => ({
    ok: true, schema_version: SCHEMA_VERSION,
    cards: (db.prepare("SELECT COUNT(*) n FROM cards").get() as { n: number }).n,
    last_ingest: (db.prepare("SELECT value FROM meta WHERE key = 'last_ingest'").get() as { value: string } | undefined)?.value ?? null,
  }));
  route("GET", /^\/api\/decks\/brackets$/, actor => deckBrackets(db, actor));
  route("GET", /^\/api\/decks$/, (actor) => listDecks(db, actor));
  route("POST", /^\/api\/decks$/, (actor, _p, body) => withTransaction(db, () => {
    spend(actor, "deck");
    const id = createDeck(db, actor, String(body.name ?? ""), { category: body.category, format: body.format });
    if (body.category !== undefined) setDeckCategory(db, actor, id, body.category);
    // A deck started from its commander: one act, so a failed add leaves no deck.
    if (body.commander != null) applyChanges(db, actor, id, [{ action: "add", oracle_id: String(body.commander), role: "commander" }], { kind: "edit" });
    return { state: state(actor, id) };
  }));
  route("GET", /^\/api\/decks\/(\d+)$/, (actor, [id]) => ({ state: state(actor, num(id)) }));
  route("PATCH", /^\/api\/decks\/(\d+)$/, (actor, [id], body) => withTransaction(db, () => {
    if (body.name !== undefined) renameDeck(db, actor, num(id), String(body.name));
    if (body.category !== undefined) setDeckCategory(db, actor, num(id), body.category);
    if (body.cover_oracle_id !== undefined) setDeckCover(db, actor, num(id), body.cover_oracle_id === null ? null : String(body.cover_oracle_id));
    if (body.format !== undefined) applyChanges(db, actor, num(id), [], { kind: "edit", format: requireFormat(String(body.format)) });
    if (body.parent_id !== undefined)
      setDeckParent(db, actor, num(id), body.parent_id == null ? null : num(body.parent_id));
    return { state: state(actor, num(id)) };
  }));
  route("DELETE", /^\/api\/decks\/(\d+)$/, (actor, [id]) => {
    deleteDeck(db, actor, num(id));
    return { ok: true };
  });
  route("POST", /^\/api\/decks\/(\d+)\/fork$/, (actor, [id], body) => (spend(actor, "deck"), {
    state: state(actor, forkDeck(db, actor, num(id), String(body.name ?? ""))),
  }));
  route("GET", /^\/api\/decks\/(\d+)\/compare$/, (actor, [id], _b, url) => {
    const other = url.searchParams.get("other"), slug = url.searchParams.get("slug");
    return compareDecks(db, actor, num(id), slug ? { slug } : other ? num(other) : undefined);
  });

  // ---------- sharing (contract §18) ----------
  route("PATCH", /^\/api\/decks\/(\d+)\/sharing$/, (actor, [id], body) => withTransaction(db, () => {
    if (body.visibility === "public" || body.visibility === "unlisted") spend(actor, "publish");
    if (body.visibility !== undefined) setVisibility(db, actor, num(id), body.visibility);
    if (body.publish_decisions !== undefined) setPublishDecisions(db, actor, num(id), body.publish_decisions);
    return { state: state(actor, num(id)) };
  }));
  route("PATCH", /^\/api\/decks\/(\d+)\/log\/(\d+)$/, (actor, [id, logId], body) => {
    // The deck first, and one answer for every miss, so log ids cannot be mapped to other users' decks.
    requireDeckOwner(db, actor, num(id), "change what this deck publishes");
    if (!db.prepare("SELECT 1 FROM log WHERE id = ? AND deck_id = ?").get(num(logId), num(id)))
      throw new ServiceError(`There is no deck ${num(id)}. List the decks to see which ids exist.`, 404);
    hideLogEntry(db, actor, num(logId), body.hidden);
    return { state: state(actor, num(id)) };
  });
  // Browse (§18.6): Public decks only, as tiles from the §18.3 allowlist.
  publicRoute(/^\/api\/public\/decks$/, (viewer, _p, _b, url) => {
    const q = url.searchParams, int = (key: string, min = 0) => q.get(key) ? num(q.get(key), key, min) : undefined;
    return listPublicDecks(db, viewer, {
      q: q.get("q") ?? undefined, colors: q.get("colors") ?? undefined, commander: q.get("commander") ?? undefined, format: q.get("format") ?? undefined,
      name: q.get("name") ?? undefined, creator: q.get("creator") ?? undefined,
      include: q.getAll("include"), exclude: q.getAll("exclude"), complete: q.get("complete") === "true",
      sort: (q.get("sort") ?? undefined) as PublicDeckSort | undefined,
      max_cents: int("max_cents"), bracket: int("bracket", 1), page: int("page", 1), limit: int("limit", 1),
    });
  });
  // Reading the page counts a view (§19.7); a HEAD probe or an export does not.
  publicRoute(/^\/api\/public\/decks\/([0-9A-Za-z]+)$/, (viewer, [slug], _b, _u, req) => {
    if (req.method === "GET") recordView(db, requireViewableDeck(db, viewer, slug), viewer, { address: clientIp(req), userAgent: req.headers["user-agent"] });
    return { deck: publicDeckState(db, viewer, slug) };
  });
  publicRoute(/^\/api\/public\/decks\/([0-9A-Za-z]+)\/export$/, (viewer, [slug], _b, url) =>
    exportPublicDeck(db, viewer, slug, { printings: url.searchParams.get("printings") !== "off", categories: url.searchParams.get("categories") !== "off", includeMaybe: url.searchParams.get("include_maybe") === "on" }));
  publicRoute(/^\/api\/public\/users\/([a-z0-9_-]+)$/i, (viewer, [handle]) => ({ profile: publicProfile(db, viewer, handle) }));
  route("POST", /^\/api\/public\/decks\/([0-9A-Za-z]+)\/fork$/, (actor, [slug], body) => (spend(actor, "deck"), {
    state: state(actor, forkDeck(db, actor, { slug }, String(body.name ?? ""))),
  }));

  publicRoute(/^\/api\/cards\/([0-9a-z-]+)\/paper-printings$/, (viewer, [id]) => {
    const { currency } = priceResolver(db, viewer);
    return { currency, printings: listPrintings(db, id, currency) };
  });
  publicRoute(/^\/api\/cards\/([0-9a-z-]+)\/table$/, (viewer, [id]) => ({ card: tokenSource(db, viewer, id) }));
  // Owner's private solo table: capability-layer permissions and validation.
  // History comes as steps; a write answers lean when it can.
  route("GET", /^\/api\/decks\/(\d+)\/playtest$/, (actor, [id], _body, url) => readPlaytest(db, actor, num(id), url.searchParams.get("held")));
  route("POST", /^\/api\/decks\/(\d+)\/playtest$/, (actor, [id], body) => ({ playtest: startPlaytest(db, actor, num(id), body) }));
  route("POST", /^\/api\/decks\/(\d+)\/playtest\/actions$/, (actor, [id], body) => changePlaytest(db, actor, num(id), body, "lean"));
  route("PATCH", /^\/api\/decks\/(\d+)\/playtest\/ui$/, (actor, [id], body) => savePlaytestUi(db, actor, num(id), body, "lean"));
  route("POST", /^\/api\/decks\/(\d+)\/playtest\/observations$/, (actor, [id], body) => ({ memory: saveObservation(db, actor, num(id), body) }));

  // ---------- cards in a deck ----------
  route("POST", /^\/api\/decks\/(\d+)\/cards$/, (actor, [id], body) => withTransaction(db, () => {
    const deckId = num(id);
    const oracleId = String(body.oracle_id);
    addCard(db, actor, deckId, oracleId, body);
    return { state: state(actor, deckId) };
  }));
  route("PATCH", /^\/api\/decks\/(\d+)\/cards\/([0-9a-z-]+)$/, (actor, [id, oid], body) => withTransaction(db, () => {
    const deckId = num(id);
    patchCard(db, actor, deckId, oid, body.quantity === undefined ? body : { ...body, quantity: num(body.quantity) });
    return { state: state(actor, deckId) };
  }));
  route("DELETE", /^\/api\/decks\/(\d+)\/cards\/([0-9a-z-]+)$/, (actor, [id, oid], body) => {
    const deckId = num(id);
    removeCard(db, actor, deckId, oid, body.expected);
    return { state: state(actor, deckId) };
  });
  route("GET", /^\/api\/decks\/(\d+)\/cards\/([0-9a-z-]+)\/history$/, (actor, [id, oid]) => ({
    decisions: cardHistory(db, actor, num(id), oid, 20),
    ownership: ownershipEvidence(db, actor, oid),
    memories: memoriesForCards(db, actor, [oid], num(id)).get(oid) ?? [],
  }));

  // ---------- slots and tags ----------
  route("POST", /^\/api\/decks\/(\d+)\/slots$/, (actor, [id], body) => {
    createSlot(db, actor, num(id), String(body.name ?? ""), body.target_min ?? null, body.target_max ?? null);
    return { state: state(actor, num(id)) };
  });
  route("PATCH", /^\/api\/decks\/(\d+)\/slots\/(\d+)$/, (actor, [id, sid], body) => {
    updateSlot(db, actor, num(id), num(sid), {
      name: body.name,
      targetMin: body.target_min,
      targetMax: body.target_max,
    });
    return { state: state(actor, num(id)) };
  });
  route("DELETE", /^\/api\/decks\/(\d+)\/slots\/(\d+)$/, (actor, [id, sid]) => {
    deleteSlot(db, actor, num(id), num(sid));
    return { state: state(actor, num(id)) };
  });
  route("POST", /^\/api\/decks\/(\d+)\/tags$/, (actor, [id], body) => {
    createTag(db, actor, num(id), String(body.name ?? ""));
    return { state: state(actor, num(id)) };
  });
  route("PATCH", /^\/api\/decks\/(\d+)\/tags\/(\d+)$/, (actor, [id, tid], body) => {
    renameTag(db, actor, num(id), num(tid), String(body.name ?? ""));
    return { state: state(actor, num(id)) };
  });
  route("DELETE", /^\/api\/decks\/(\d+)\/tags\/(\d+)$/, (actor, [id, tid]) => {
    deleteTag(db, actor, num(id), num(tid));
    return { state: state(actor, num(id)) };
  });

  // ---------- proposals and decisions (contract §8) ----------
  const inbox = (actor: Actor) => ({
    proposals: listProposals(db, actor, { status: "open" }).filter(p => requireDeck(db, actor, p.deck_id).category !== "archived"),
    document_edits: listDocumentEdits(db, actor, { status: "pending" }).filter(e => e.deck_id == null || requireDeck(db, actor, e.deck_id).category !== "archived"),
    unreviewed: unreviewedCount(db, actor),
    playgroups: actor.via === "ui" ? playgroupInbox(db, actor) : { invites: [], mentions: [] },
    comments: actor.via === "ui" ? commentInbox(db, actor) : [],
  });
  route("GET", /^\/api\/inbox$/, inbox);
  route("GET", /^\/api\/proposal-history$/, (actor) => ({
    proposals: listProposals(db, actor), document_edits: listDocumentEdits(db, actor),
  }));
  // A review is applied in one act and undone in one act (contract §8).
  route("POST", /^\/api\/decks\/(\d+)\/review$/, (actor, [id], body) => {
    const log_ids = applyReview(db, actor, num(id), num(body.expected_revision, "expected_revision"), body.decisions);
    return { state: state(actor, num(id)), inbox: inbox(actor), log_ids };
  });
  route("POST", /^\/api\/decks\/(\d+)\/review\/undo$/, (actor, [id], body) => {
    const skipped = undoReview(db, actor, num(id), body.log_ids);
    return { state: state(actor, num(id)), inbox: inbox(actor), skipped };
  });
  route("POST", /^\/api\/document-edits\/(\d+)\/rule$/, (actor, [editId], body) => {
    if (body.outcome !== "accept" && body.outcome !== "reject")
      throw new ServiceError("A decision's outcome is 'accept' or 'reject'");
    const edit = getDocumentEdit(db, actor, num(editId), true);
    ruleDocumentEdit(db, actor, num(editId), body.outcome, String(body.reason ?? ""), { expected_revision: body.expected_revision, acknowledge_stale: body.acknowledge_stale, expected_documents: body.expected_documents });
    return {
      ...(edit?.deck_id != null ? { state: state(actor, edit.deck_id) } : { profile: getProfile(db, actor) }),
      inbox: inbox(actor),
    };
  });
  route("POST", /^\/api\/decks\/(\d+)\/log\/(\d+)\/undo$/, (actor, [id, logId]) => {
    if (!db.prepare("SELECT 1 FROM log WHERE id = ? AND deck_id = ?").get(num(logId), num(id)))
      throw new ServiceError("Log entry does not belong to this deck", 404);
    // A decision on a proposal is undone with the review it came from: its
    // changes go back in front of the owner.
    const decision = db.prepare("SELECT 1 FROM log WHERE id = ? AND proposal_id IS NOT NULL AND kind IN ('accept', 'reject')").get(num(logId));
    const skipped = decision ? undoReview(db, actor, num(id), [num(logId)]) : undo(db, actor, num(logId)).skipped;
    return { state: state(actor, num(id)), inbox: inbox(actor), skipped };
  });
  route("GET", /^\/api\/log$/, (actor, _p, _b, url) =>
    listLog(db, actor, {
      deckId: url.searchParams.get("deck") ? num(url.searchParams.get("deck")) : undefined,
      unreviewedOnly: url.searchParams.get("unreviewed") === "1",
      limit: num(url.searchParams.get("limit") ?? 100),
    }),
  );

  // ---------- deck power (contract §5.7) ----------
  route("GET", /^\/api\/decks\/(\d+)\/power$/, (actor, [id]) => getPower(db, actor, num(id)));
  route("PUT", /^\/api\/decks\/(\d+)\/power\/target$/, (actor, [id], body) => {
    setPowerTarget(db, actor, num(id), body.target);
    return { state: state(actor, num(id)) };
  });
  route("POST", /^\/api\/decks\/(\d+)\/power\/assessments$/, (actor, [id], body) => {
    const assessmentId = recordPowerAssessment(db, actor, num(id), body);
    return { assessment_id: assessmentId, state: state(actor, num(id)) };
  });

  // ---------- documents (contract §6) ----------
  route("PUT", /^\/api\/decks\/(\d+)\/brief$/, (actor, [id], body) => {
    updateBrief(db, actor, num(id), { thesis: body.thesis, constraints_md: body.constraints_md },
      { thesis: body.expected?.thesis, constraints_md: body.expected?.constraints_md });
    return { state: state(actor, num(id)) };
  });
  route("POST", /^\/api\/decks\/(\d+)\/engines$/, (actor, [id], body) => {
    setEngine(db, actor, num(id), String(body.name ?? ""), String(body.description ?? ""), body.pieces ?? []);
    return { state: state(actor, num(id)) };
  });
  route("DELETE", /^\/api\/decks\/(\d+)\/engines\/(\d+)$/, (actor, [id, engineId]) => {
    removeEngine(db, actor, num(id), num(engineId));
    return { state: state(actor, num(id)) };
  });
  route("GET", /^\/api\/profile$/, (actor) => ({ profile: getProfile(db, actor) }));
  route("PUT", /^\/api\/profile$/, (actor, _p, body) => {
    setProfile(db, actor, String(body.body_md ?? ""));
    return { profile: getProfile(db, actor) };
  });

  // §11: optional cards the installed data lacks are skipped and named.
  route("POST", /^\/api\/demo$/, (actor) => {
    const { deckId, missing } = createDemo(db, actor);
    return { state: state(actor, deckId), missing };
  });

  // ---------- memories (contract §7.5) ----------
  route("GET", /^\/api\/memories$/, (actor, _p, _b, url) => {
    const q = url.searchParams;
    const global = loadScope(db, actor, "global");
    const memories = listMemories(db, actor, {
        scope: (q.get("scope") as "global" | "deck" | null) ?? undefined,
        deckId: q.get("deck") ? num(q.get("deck")) : undefined,
        cardId: q.get("card") ?? undefined,
        query: q.get("q") ?? undefined,
        status: (q.get("status") as any) ?? "active",
        basis: q.get("basis") === "stated" || q.get("basis") === "inferred" ? q.get("basis") as "stated" | "inferred" : undefined,
        // The page is a browse: a search filters it, newest revision first,
        // so the keyset cursor (the last row's revised_at and id) holds.
        byRevision: true,
        before: memoryCursor(q), limit: 101,
      });
    return {
      memories: memories.slice(0, 100), has_more: memories.length > 100,
      scopes: db.prepare("SELECT id, name, category FROM decks WHERE user_id = ? ORDER BY name").all(actor.user_id) as Array<{ id: number; name: string; category: string }>,
      budgets: getBudgets(db, actor),
      global_budget: { budget: global.budget, used: global.used, omitted: global.omitted },
    };
  });
  route("POST", /^\/api\/memories$/, (actor, _p, body) => ({
    memory: remember(db, actor, {
      text: String(body.text ?? ""),
      scope: body.scope,
      deck_id: body.deck_id ?? null,
      cards: body.cards ?? [],
      basis: body.basis,
    }).memory,
  }));
  route("PATCH", /^\/api\/memories\/(\d+)$/, (actor, [id], body) => ({
    memory: reviseMemory(db, actor, num(id), body),
  }));
  route("GET", /^\/api\/memories\/(\d+)$/, (actor, [id]) => ({ memory: getMemory(db, actor, num(id)) }));

  // ---------- activity, stats, focus, settings ----------
  // The sidebar presence: a real agent's latest write, never the sample's.
  route("GET", /^\/api\/activity\/latest$/, (actor) => latestActivity(db, actor));
  // Keyset pages of 100 (§11); the agent filter applies before the page.
  route("GET", /^\/api\/activity$/, (actor, _p, _b, url) => {
    const q = url.searchParams;
    return activityPage(db, actor, {
      limit: Math.min(100, num(q.get("limit") ?? 100, "limit", 1)),
      beforeId: q.has("before_id") ? num(q.get("before_id"), "before_id", 1) : undefined,
      actorLabel: q.get("actor") || undefined,
    });
  });
  route("GET", /^\/api\/focus$/, (actor) => ({ focus: getFocus(db, actor) }));
  const settings = (actor: Actor) => {
    const cards = db.prepare("SELECT COUNT(*) n FROM cards").get() as { n: number };
    const ingested = db.prepare("SELECT value FROM meta WHERE key = 'last_ingest'").get() as
      | { value: string }
      | undefined;
    const usage = (scope: "global" | "deck", deckId?: number) => {
      const { budget, used, omitted } = loadScope(db, actor, scope, deckId);
      return { budget, used, omitted };
    };
    return {
      ...uiPreferences(db, actor),
      memory_usage: [
        { name: "Global", deck_id: null, ...usage("global") },
        ...listDecks(db, actor).map(deck => ({ name: deck.name, deck_id: deck.id, ...usage("deck", deck.id) })),
      ],
      jobs: opts.jobs?.status() ?? null,
      budgets: getBudgets(db, actor),
      price_source: getPriceSource(db, actor),
      cards: { count: cards.n, updated_at: ingested?.value ?? null, prices: priceStatus(db, priceResolver(db, actor).store) },
      agent: {
        url: `${mode === "hosted" ? publicOrigin() : `http://127.0.0.1:${opts.port ?? 8787}`}${MCP_PATH}`,
        mode,
        tokens: listTokens(db, actor),
        oauth_clients: mode === "hosted" ? connectedClients(db,actor) : [],
        oauth_usage: mode === "hosted" ? db.prepare("SELECT client_id,label,last_used_at FROM oauth_usage WHERE user_id=? ORDER BY last_used_at DESC").all(actor.user_id) : [],
        ...(mode === "local" ? { stdio_command: `node ${join(PKG_ROOT, "src", "mcp", "stdio.ts")}` } : {}),
      },
    };
  };
  route("PUT", /^\/api\/preferences\/folders$/, (actor, _p, body) => saveDeckLayout(db, actor, body));
  route("POST", /^\/api\/preferences\/sleeves$/, (actor, _p, body) => changeSleeves(db, actor, body));
  route("PUT", /^\/api\/preferences\/table$/, (actor, _p, body) => saveTableLook(db, actor, body));
  route("GET", /^\/api\/preferences$/, actor => uiPreferences(db, actor));
  route("GET", /^\/api\/agents$/, actor => agentConnections(db, actor));
  route("GET", /^\/api\/settings$/, settings);
  route("PUT", /^\/api\/settings$/, (actor, _p, body) => withTransaction(db, () => {
    if (body.sidebar_collapsed !== undefined) setSidebarCollapsed(db, actor, body.sidebar_collapsed);
    if (body.price_source) setPriceSource(db, actor, body.price_source);
    if (body.budgets) setBudgets(db, actor, body.budgets);
    return settings(actor);
  }));
  // Self-hosted servers (docs/self-hosted-server.md): the owner's signed-in
  // UI session approves a pairing code; "preview" routes do not mutate.
  route("GET", /^\/api\/servers$/, actor => ({ servers: listServers(db, actor) }));
  route("POST", /^\/api\/servers\/connect\/preview$/, (actor, _p, body) => ({ pairing: pairingDetails(db, actor, body.code) }));
  route("POST", /^\/api\/servers\/connect$/, (actor, _p, body) => ({ server: approvePairing(db, actor, body.code, body.name) }));
  route("PATCH", /^\/api\/servers\/([a-f0-9]{32})$/, (actor, [id], body) => ({ server: renameServer(db, actor, id, body.name) }));
  route("DELETE", /^\/api\/servers\/([a-f0-9]{32})$/, (actor, [id]) => {
    removeServer(db, actor, id);
    // The key is revoked; its open relay connection ends now, not at the next heartbeat.
    application?.revoked?.(id);
    return { ok: true };
  });
  route("POST", /^\/api\/settings\/tokens$/, (actor, _p, body) => createToken(db, actor, String(body.label ?? "")));
  route("DELETE", /^\/api\/settings\/tokens\/(\d+)$/, (actor, [id]) => {
    revokeToken(db, actor, num(id, "token id", 1));
    return { ok: true };
  });
  route("POST", /^\/api\/cards\/refresh$/, (actor) => {
    requireAdmin(db, actor);
    if (!opts.jobs) throw new ServiceError("Background jobs are not configured", 503);
    opts.jobs.enqueue("refresh");
    return settings(actor);
  });

  // ---------- Archidekt interop (contract §12) ----------
  route("GET", /^\/api\/decks\/(\d+)\/export$/, (actor, [id], _b, url) =>
    exportDeck(db, actor, num(id), {
      printings: url.searchParams.get("printings") !== "off", categories: url.searchParams.get("categories") !== "off",
      oracleIds: url.searchParams.has("oracle_ids") ? url.searchParams.get("oracle_ids")!.split(",").filter(Boolean) : undefined,
      includeMaybe: url.searchParams.get("include_maybe") === "on",
    }),
  );
  route("POST", /^\/api\/decks\/import\/preview$/, (actor, _ids, body) =>
    previewImport(db, actor, null, String(body.text ?? ""), readImportChoices(body.choices), body.format),
  );
  route("POST", /^\/api\/decks\/(\d+)\/import\/preview$/, (actor, [id], body) =>
    previewImport(db, actor, num(id), String(body.text ?? ""), readImportChoices(body.choices)),
  );
  route("POST", /^\/api\/decks\/(\d+)\/import$/, (actor, [id], body) => {
    const r = applyImport(db, actor, num(id), String(body.text ?? ""), body.note, readImportChoices(body.choices));
    return { import: r, state: state(actor, num(id)) };
  });

  // ---------- card search ----------
  publicRoute(/^\/api\/resolve$/, (viewer, _p, _b, url) => {
    const name = url.searchParams.get("name") ?? "";
    const matches = priceResolver(db, viewer).resolve(cardsNamed(db, name));
    return { matches, suggestions: matches.length ? [] : suggestNames(db, name) };
  });
  publicRoute(/^\/api\/search$/, (actor, _p, _b, url) => {
    const q = url.searchParams.get("q") ?? "";
    const deckParam = url.searchParams.get("deck");
    const sort = SEARCH_SORTS.find((s) => s === (url.searchParams.get("sort") ?? "match"));
    if (!sort) throw new ServiceError(`Sort by one of: ${SEARCH_SORTS.join(", ")}`);
    try {
      return search(db, actor, q, {
        sort,
        limit: Math.min(num(url.searchParams.get("limit") ?? 30), MAX_RESULTS),
        deckId: deckParam ? num(deckParam) : undefined,
        filterByDeckIdentity: url.searchParams.get("filter") !== "off",
        tokens: url.searchParams.get("tokens") === "on",
      });
    } catch (e) {
      if (e instanceof SearchError) throw new ServiceError(e.message);
      throw e;
    }
  });

  // Shared token facts by oracle id, readable without an account (§18.6): the
  // tokens a table's cards make, never a catalog dump. `ids`: a playtest's own
  // tokens, for the board it sends the engine.
  publicRoute(/^\/api\/token-printings$/, (_viewer, _p, _b, url) => {
    const list = (name: string) => (url.searchParams.get(name) ?? "").split(",").filter(Boolean);
    return url.searchParams.has("ids") ? knownTokens(db, list("ids")) : tokenPrintings(db, list("made_by"));
  });

  const quiet = new Set(["/api/focus"]);
  const reportFocus: Handler = (actor, _p, body) => {
    const before = getFocus(db, actor);
    const accepted = setFocus(db, actor, body.deck_id ?? null, Array.isArray(body.selected) ? body.selected.map(String) : [],
      { tab_id: body.tab_id, sequence: body.sequence, claim: body.claim });
    const focus = getFocus(db, actor);
    // A renewal of the same deck and selection changes nothing anyone shows; only real changes refetch.
    const changed = before?.stale !== focus?.stale || before?.deck_id !== focus?.deck_id || before?.selected.join("\n") !== focus?.selected.join("\n");
    if (accepted && changed) notify(actor.user_id, { kind: "focus", resources: ["focus"] });
    return { accepted, focus };
  };
  route("PUT", /^\/api\/focus$/, reportFocus);
  route("POST", /^\/api\/focus$/, reportFocus); // pagehide beacon, same origin and actor checks

  // ---------- plumbing ----------
  const MIME: Record<string, string> = {
    ".html": "text/html",
    ".js": "text/javascript",
    ".css": "text/css",
    ".svg": "image/svg+xml",
    ".ico": "image/x-icon",
    ".woff2": "font/woff2",
    ".png": "image/png",
  };

  const COMPRESSIBLE_ASSET = new Set([".js", ".css", ".svg"]);
  const ASSET_CACHE_BYTES = 16 * 1024 * 1024;
  const assetCache = new Map<string, Buffer>();
  let assetCacheBytes = 0;
  function cacheAsset(key: string, data: Buffer) {
    if (data.length > ASSET_CACHE_BYTES || assetCache.has(key)) return;
    while (assetCacheBytes + data.length > ASSET_CACHE_BYTES && assetCache.size) {
      const [oldest, value] = assetCache.entries().next().value!;
      assetCache.delete(oldest); assetCacheBytes -= value.length;
    }
    assetCache.set(key, data); assetCacheBytes += data.length;
  }
  function cachedAsset(key: string): Buffer | undefined {
    const hit = assetCache.get(key);
    if (!hit) return undefined;
    assetCache.delete(key); assetCache.set(key, hit);
    return hit;
  }

  function serveStatic(pathname: string, res: ServerResponse, viewer: Actor | null, req: IncomingMessage): boolean {
    const root = resolve(opts.webDist ?? WEB_DIST);
    if (mode === "local" && ["/privacy","/terms"].includes(pathname)) return false;
    if (pathname.startsWith("/mcp") || /^\/(api|\.well-known)(\/|$)/.test(pathname)) return false;
    if (pathname.startsWith("/assets/") && (pathname.endsWith(".br") || pathname.endsWith(".gz"))) return false;
    const file = resolve(root, pathname === "/" ? "index.html" : pathname.slice(1));
    if (!file.startsWith(root + sep)) return false;
    // Every other extensionless path gets the app, which draws its own 404
    // page; the status still says whether the product owns the address.
    const asset = existsSync(file) && statSync(file).isFile();
    const target = asset ? file : !extname(pathname) ? join(root, "index.html") : null;
    const status = asset || opts.isApplicationPath?.(pathname) ? 200 : 404;
    if (!target || !existsSync(target)) return false;
    try {
      // Shared pages carry their own link-preview tags (§18.5), and say 404
      // when this requester cannot read what they name.
      const preview = target.endsWith("index.html")
        ? linkPreview(db, viewer, pathname, mode === "hosted" ? publicOrigin() : `http://${req.headers.host ?? "127.0.0.1"}`)
        : null;
      if (preview) {
        res.writeHead(preview.status, { "Content-Type": "text/html; charset=utf-8", "Cache-Control": mode === "hosted" ? "no-store" : "no-cache" });
        res.end(withPreview(readFileSync(target, "utf8"), preview));
        return true;
      }
      const ext = extname(target);
      const contentType = MIME[ext] ?? "application/octet-stream";
      const immutable = pathname.startsWith("/assets/");
      const cacheControl = immutable ? "public, max-age=31536000, immutable" : mode === "hosted" ? "no-store" : "no-cache";
      const head = req.method === "HEAD";
      if (immutable && COMPRESSIBLE_ASSET.has(ext)) {
        const accepted = acceptedEncodings(req);
        for (const enc of accepted) {
          const sibling = `${target}.${enc === "br" ? "br" : "gz"}`;
          if (!existsSync(sibling)) continue;
          const siblingStat = statSync(sibling);
          if (!siblingStat.isFile()) continue;
          const key = `${sibling}\0${siblingStat.mtimeMs}\0${siblingStat.size}`;
          let data = cachedAsset(key);
          if (!data) { data = readFileSync(sibling); cacheAsset(key, data); }
          res.writeHead(status, {
            "Content-Type": contentType,
            "Content-Encoding": enc,
            "Content-Length": String(data.length),
            Vary: "Accept-Encoding",
            "Cache-Control": cacheControl,
          });
          res.end(head ? undefined : data);
          return true;
        }
        const content = readFileSync(target);
        res.writeHead(status, {
          "Content-Type": contentType,
          "Content-Length": String(content.length),
          Vary: "Accept-Encoding",
          "Cache-Control": cacheControl,
        });
        res.end(head ? undefined : content);
        return true;
      }
      const content = readFileSync(target);
      res.writeHead(status, {
        "Content-Type": contentType,
        "Content-Length": String(content.length),
        "Cache-Control": cacheControl,
      });
      res.end(head ? undefined : content);
      return true;
    } catch { return false; }
  }

  async function readJson(req: IncomingMessage): Promise<Record<string, any>> {
    const body=await readRequestBody(req);
    if(!body.length)return {};
    if(req.headers["content-type"]?.split(";")[0].trim().toLowerCase()!=="application/json") throw new ServiceError("Content-Type must be application/json",415);
    try {
      const value:unknown=JSON.parse(body.toString("utf8"));
      if(!value || typeof value!=="object" || Array.isArray(value))throw Error();
      return value as Record<string,any>;
    }catch{throw new ServiceError("JSON body must be a valid object");}
  }

  const gate=databaseGate(db);
  const withDatabase = <T>(work:()=>T|Promise<T>):Promise<T> => mode === "hosted" ? gate.run(work) : Promise.resolve(work());
  const cardImages = createCardImages(db, withDatabase, artPrintings.offered, opts.cardImages);
  const server: Server = createServer((req, res) => logging.request(req, res, async () => {
    securityHeaders(res,mode);
    if(mode === "hosted")res.setHeader("Cache-Control","no-store");
    const url = new URL(req.url ?? "/", "http://127.0.0.1");
    // Only project browser card fields. Native presentation bytes, stored
    // snapshots, agent responses and idempotency records keep source facts.
    let backdrop: ReturnType<typeof visitBackdrop> = null;
    const json = (status: number, data: unknown, publicImages = false) => {
      const body = JSON.stringify(data, function (field, value) {
        if (typeof value !== "string" || !field.startsWith("image_")) return value;
        switch (field) {
          case "image_normal": case "image_small": case "image_back": case "image_art_crop":
            return imagePath(value, publicImages || this === backdrop ? "public" : "private");
          default: return value;
        }
      });
      const playtest = PLAYTEST_PATH.test(url.pathname), packed = compressed(req, body, playtest);
      if (!packed) {
        res.writeHead(status, { "Content-Type": "application/json", Vary: "Accept-Encoding" });
        return void res.end(body);
      }
      res.writeHead(status, { "Content-Type": "application/json", "Content-Encoding": packed.encoding, Vary: "Accept-Encoding", "Content-Length": packed.data.length });
      res.end(packed.data);
    };

    try {
      // Railway health probes use their own Host. This public response has no auth or tenant data.
      if(mode === "hosted" && req.method === "GET" && url.pathname === "/api/health")return json(200,{ok:true,schema_version:SCHEMA_VERSION});
      if(mode === "hosted") {
        if(!allowedRequest(req,mode))return json(403,{error:"Host or Origin is not allowed"});
        await readRequestBody(req);
      }
      await auth?.ready;
      if (url.pathname === MCP_PATH || url.pathname.startsWith(`${MCP_PATH}/`))
        return await agents.handle(req, res);

      if (!allowedRequest(req, mode)) return json(403, { error: "This app only answers requests from this machine." });
      if (mode === "hosted" && /^\/(api\/(auth|signup)|\.well-known)(\/|$)/.test(url.pathname)) {
        if(url.pathname === "/api/auth/oauth2/token") {
          const raw=(await readRequestBody(req)).toString("utf8");
          let id="";
          try {id=req.headers["content-type"]?.startsWith("application/json")?String(JSON.parse(raw).client_id ?? ""):new URLSearchParams(raw).get("client_id") ?? "";}catch{}
          if(!id && req.headers.authorization?.startsWith("Basic "))try{id=decodeURIComponent(Buffer.from(req.headers.authorization.slice(6),"base64").toString("utf8").split(":")[0]);}catch{}
          const exists=await withDatabase(()=>db.prepare('SELECT 1 FROM oauthClient WHERE clientId=? AND (disabled IS NULL OR disabled=0)').get(id));
          rateLimit(exists?"token":"auth",exists?id:clientIp(req));
        } else rateLimit("auth",clientIp(req));
      }
      if (mode === "hosted" && req.method === "POST" && url.pathname === "/api/signup") {
        if (!auth) throw new ServiceError("Authentication is not configured",503);
        if (req.headers.origin !== publicOrigin()) throw new ServiceError("Origin is required",403);
        const body = await readJson(req); await withDatabase(()=>{
          const code=String(body.code ?? "");
          if(auth.claimsEnabled && code && !db.prepare("SELECT 1 FROM invites WHERE code=? AND used_by IS NULL").get(code))rateLimit("claim",clientIp(req));
          auth.signup(req,res,code,body.age_confirmed===true);
        }); return json(200,{ok:true});
      }
      if (mode === "hosted" && auth && (url.pathname.startsWith("/api/auth/") || url.pathname.startsWith("/.well-known/"))) {
        if (url.pathname === "/.well-known/oauth-authorization-server") req.url = "/api/auth/.well-known/oauth-authorization-server";
        // toNodeHandler uses the fixed configured issuer; forwarded headers
        // never get a chance to select a different auth origin.
        return await auth.handle(req,res);
      }
      // A self-hosted server offers its key for pairing and polls with it.
      // The key is a bearer header only, never part of the URL.
      if (url.pathname === "/api/servers/pairing") {
        if (mode === "hosted") rateLimit("server", clientIp(req));
        if (req.method === "POST") {
          const body = await readJson(req);
          return json(200, await withDatabase(() => createPairing(db, body as Parameters<typeof createPairing>[1], ipBucket(clientIp(req)))));
        }
        if (req.method !== "GET") return json(405, { error: "Method not allowed" });
        const state = await withDatabase(() => pairingState(db, hostKey(req)));
        return state ? json(200, state) : json(401, { error: "This server is not connected" });
      }
      // Hashed build assets are immutable and need no principal: resolving a
      // session and charging the per-user or per-IP budget for each one let a
      // few page loads in a row exhaust it (a deck page requests dozens).
      if ((req.method === "GET" || req.method === "HEAD") && url.pathname.startsWith("/assets/")) {
        if (serveStatic(url.pathname, res, null, req)) return;
        return json(404, { error: `Not found: ${req.method} ${url.pathname}` });
      }
      // The image service takes a short database reservation for catalog
      // membership only. No bucket or upstream read holds the gate.
      if (url.pathname.startsWith(CARD_IMAGE_ROUTE)) {
        const actor = await resolveActor(req, mode);
        logging.actor(actor);
        res.setHeader("Cache-Control", "no-store");
        if (mode === "hosted") rateLimit("card_image", actor ? String(actor.user_id) : "ip/" + ipBucket(clientIp(req)));
        return await cardImages.serve(req, res, url, actor?.via === "ui" ? actor.user_id : null);
      }
      // Profile art printings come from Scryfall (profiles.ts); the wait stays
      // outside the SQL reservation. Signed-in people in the app only.
      const printings = url.pathname.match(/^\/api\/cards\/([0-9a-f-]{36})\/printings$/);
      if (mode === "hosted" && printings && req.method === "GET") {
        const actor = await resolveActor(req, mode);
        logging.actor(actor);
        if (!actor) return json(401, { error: "Sign in is required" });
        rateLimit("ui", String(actor.user_id));
        if (actor.via !== "ui") return json(403, { error: "Profile art is chosen in the app" });
        const id = printings[1]!;
        if (!await withDatabase(() => db.prepare("SELECT 1 FROM cards WHERE oracle_id = ?").get(id)))
          return json(404, { error: "Card not found" });
        return json(200, { printings: await artPrintings.lookup(actor.user_id, id) });
      }
      // Coordinator owns short reentrant SQL reservations. Native I/O must
      // never run under the HTTP handler's database reservation.
      if (application?.matches(url)) {
        const actor = await resolveActor(req, mode);
        logging.actor(actor);
        if (!actor) return json(401, { error: "Sign in is required" });
        if (mode === "hosted") {
          // A live game's moves and reads are many and cheap, like table writes.
          rateLimit(GAME_NATIVE.test(url.pathname) ? "game" : "ui", String(actor.user_id));
          if (!["GET", "HEAD"].includes(req.method ?? "") && !stillWritable(req.method ?? "", url.pathname, {})) await withDatabase(() => requireWritable(db, actor));
          if (!["GET", "HEAD"].includes(req.method ?? "") && req.headers.origin !== publicOrigin()) return json(403, { error: "Origin is required" });
        }
        res.setHeader("Cache-Control", "no-store");
        return await application.handle({ req, res, url, actor, readJson, readRequestBody, json });
      }
      return await withDatabase(async () => {
      if (req.method === "GET" && url.pathname === "/api/session") {
        const sessionActor = await resolveActor(req,mode);
        logging.actor(sessionActor);
        const providers = [process.env.DISCORD_CLIENT_ID && process.env.DISCORD_CLIENT_SECRET ? "discord" : null, process.env.GOOGLE_CLIENT_ID && process.env.GOOGLE_CLIENT_SECRET ? "google" : null].filter(Boolean);
        if (mode === "hosted" && !sessionActor) rateLimit("unauthenticated",clientIp(req));
        backdrop = visitBackdrop(db);
        return json(200,{mode,providers,backdrop,legal:auth?.legal ?? null,invites_required:auth?.invitesRequired ?? true,claim_open:!sessionActor && !!auth?.claimsEnabled && !!db.prepare("SELECT 1 FROM users WHERE id=1 AND auth_id IS NULL").get(),
          user:sessionActor ? accountInfo(db,sessionActor) : null,
          ...(mode === "hosted" && sessionActor ? { ui_request_budget: { count: LIMITS.ui.count, window_ms: LIMITS.ui.window } } : {}),
        });
      }
      if (mode === "hosted" && req.method === "GET" && url.pathname === "/consent.js") {
        res.writeHead(200,{"Content-Type":"text/javascript"}); return void res.end(consentScript);
      }
      // Guest edits have no account dispatch, command receipts or change notifications.
      if (req.method === "POST" && url.pathname === "/api/guest/deck") {
        if (mode !== "hosted") return json(404, { error: "Guest decks require hosted mode" });
        if (req.headers.origin !== publicOrigin()) return json(403, { error: "Origin is required" });
        rateLimit("unauthenticated", clientIp(req));
        rateLimit("guest", clientIp(req));
        if ((await readRequestBody(req)).length > 640000) throw new ServiceError("Browser deck request too large", 413);
        const body = await readJson(req);
        if (body.action?.kind === "search") rateLimit("anonymous_search", clientIp(req));
        return json(200, guestDeck(db, body), true);
      }
      // Health contains shared facts only; every other API/event request needs a principal.
      const actor = url.pathname === "/api/health" ? localActor() :
        await resolveActor(req,mode);
      logging.actor(actor);
      if (mode === "hosted") {
        if (!actor || url.pathname === "/api/health") {
          rateLimit("unauthenticated",clientIp(req));
          // Anonymous search (§18.6) is as expensive as anyone's, so it has its own, lower budget per IP (/64 for IPv6).
          if (url.pathname === "/api/search") rateLimit("anonymous_search",clientIp(req));
        } else {
          // Table moves are many and cheap; their own budget keeps a fast hand from locking out the app.
          rateLimit(req.method !== "GET" && PLAYTEST_WRITE.test(url.pathname) ? "playtest" : "ui",String(actor.user_id));
          if (url.pathname === "/api/search") rateLimit("search",String(actor.user_id));
          if (url.pathname.endsWith("/compare")) rateLimit("compare",String(actor.user_id));
          if (/^\/api\/decks\/(?:\d+\/)?import(\/preview)?$/.test(url.pathname)) rateLimit("import",String(actor.user_id));
          if (url.pathname === "/api/demo") rateLimit("demo",String(actor.user_id));
        }
        if (actor && url.pathname.startsWith("/api/") && !["GET","HEAD","OPTIONS"].includes(req.method ?? "") && req.headers.origin !== publicOrigin()) return json(403,{error:"Origin is required"});
      }
      // HEAD reads a public route or page like GET (link unfurlers probe with it); Node sends no body.
      const method = req.method === "HEAD" ? "GET" : req.method;
      const anonymous = routes.some(r => r.anonymous && r.method === method && r.pattern.test(url.pathname));
      if (url.pathname.startsWith("/api/") && !actor && !anonymous) return json(401, { error: "Sign in is required" });

      if (mode === "hosted" && req.method === "GET" && url.pathname === "/consent") {
        if (!actor) { res.writeHead(302,{Location:`/${url.search}`});return void res.end(); }
        if (!auth) return json(503,{error:"Authentication is not configured"});
        const client = await auth.consentIdentity(actor, url.search.slice(1));
        const index = join(opts.webDist ?? WEB_DIST,"index.html");
        const css = existsSync(index) ? [...readFileSync(index,"utf8").matchAll(/href="([^" ]+\.css)"/g)].map(m=>m[1]) : [];
        res.writeHead(200,{"Content-Type":"text/html; charset=utf-8"});return void res.end(consentHtml(client,css));
      }

      if (req.method === "GET" && url.pathname === "/api/events") {
        res.writeHead(200, {
          "Content-Type": "text/event-stream",
          "Cache-Control": mode === "hosted" ? "no-store" : "no-cache",
          Connection: "keep-alive",
          "X-Accel-Buffering": "no",
        });
        res.write(`data: ${JSON.stringify({ kind: "connected" })}\n\n`);
        const userId = actor!.user_id;
        const userListeners = listeners.get(userId) ?? new Set<ServerResponse>();
        userListeners.add(res);
        listeners.set(userId, userListeners);
        const heartbeat = setInterval(() => res.write(": heartbeat\n\n"), 25_000);
        heartbeat.unref();
        res.on("close", () => { clearInterval(heartbeat); userListeners.delete(res); if (!userListeners.size) listeners.delete(userId); });
        return;
      }

      for (const r of routes) {
        if (r.method !== req.method && !(req.method === "HEAD" && r.method === "GET")) continue;
        const m = url.pathname.match(r.pattern);
        if (!m) continue;
        const body = req.method === "GET" ? {} : await readJson(req);
        validateNumbers(body);
        if (mode === "hosted" && r.mutates && actor && !stillWritable(req.method!, url.pathname, body)) requireWritable(db, actor);
        // Wrong pairing codes cost the caller's guess budget, like invite codes.
        if (mode === "hosted" && /^\/api\/servers\/connect(?:\/preview)?$/.test(url.pathname) && !pairingPending(db, body.code)) rateLimit("claim", clientIp(req));
        const isCommand = r.mutates && /^\/api\/(?:decks(?:\/|$)|memories(?:\/|$)|profile(?:\/|$)|document-edits(?:\/|$)|demo$|public\/decks\/.+\/fork$)/.test(url.pathname);
        const target = url.pathname.match(/^\/api\/decks\/(\d+)/)?.[1];
        const operation = `${req.method} ${url.pathname}`;
        const outcome = isCommand ? withReadContext(() => executeCommand(db, actor!, {
          operation, input: body, idempotency_key: typeof req.headers["idempotency-key"] === "string" ? req.headers["idempotency-key"] : undefined,
          ...(target ? { deck: () => Number(target), expected_revision: body.expected_revision, expected_edit_version: body.expected_edit_version } : {}),
        }, () => {
          const value = r.handler(actor!, m.slice(1), body, url, req);
          if (value instanceof Promise) throw new Error("Commands must finish synchronously inside the transaction");
          return value;
        })) : null;
        const result = outcome ? { ...(outcome.value as object), command: outcome.command } : await withReadContext(() => r.handler(r.anonymous ? actor : actor!, m.slice(1), body, url, req));
        // Showing or hiding UI controls changes no data any view displays, so it
        // must not make every open view refetch (a price-source change still does).
        const preferenceOnly = url.pathname === "/api/preferences/sleeves" || url.pathname === "/api/preferences/table" || url.pathname === "/api/preferences/folders" || url.pathname === "/api/settings" && Object.keys(body).length > 0 && Object.keys(body).every(k => k === "sidebar_collapsed");
        if (r.mutates && !outcome?.command.replayed && url.pathname !== "/api/account" && !url.pathname.startsWith("/api/lobbies/") && !quiet.has(url.pathname)) notify(actor!.user_id, {
          kind: url.pathname.split("/")[2] ?? "change",
          resources: preferenceOnly ? ["preferences"] : outcome?.command.resources ?? commandResources(operation),
          global_resources: outcome?.command.global_resources,
          ...(outcome?.command.deck_ids.length ? { deck_ids: outcome.command.deck_ids } : target ? { deck_id: Number(target) } : {}),
        });
        // Even a public profile or shared deck can include extra material
        // for a signed-in owner or moderator. Browse is always public.
        return json(200, result, r.anonymous && (!actor || url.pathname === "/api/public/decks"));
      }
      if ((req.method === "GET" || req.method === "HEAD") && !url.pathname.startsWith("/api/") && serveStatic(url.pathname, res, actor, req))
        return;
      json(404, { error: `Not found: ${req.method} ${url.pathname}` });
      });
    } catch (e: any) {
      logging.error(e);
      if (res.headersSent) return void res.end();
      if (e instanceof RateLimitError) {
        res.setHeader("Retry-After",String(e.retryAfter));
        if (e.kind === "ui") res.setHeader("X-Multiverse-UI-Limit","1");
      }
      if (e instanceof ActionLimitError) res.setHeader("Retry-After",String(e.retryAfter));
      if (e instanceof AppError) return json(e.status, { error: e.message });
      json(500, { error: "Something went wrong on our side. Try again in a moment." });
    }
  }));

  // RFC 6455 §4.1 opening handshakes arrive here, outside the request
  // handler. Only self-hosted servers with a valid host key may upgrade.
  // Railway passes WebSocket upgrades through and exempts the connections
  // from its request duration and idle limits:
  // https://docs.railway.com/networking/public-networking/specs-and-limits#technical-specifications
  server.on("upgrade", (req: IncomingMessage, socket: Duplex, head: Buffer) => {
    socket.on("error", () => socket.destroy());
    const refuse = (status: string) => void socket.end(`HTTP/1.1 ${status}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n`);
    void (async () => {
      const url = new URL(req.url ?? "/", "http://127.0.0.1");
      if (!application?.upgrade || url.pathname !== SERVER_RELAY_PATH || url.search) return refuse("404 Not Found");
      // Servers are not browsers. Refusing every Origin keeps pages, even
      // our own, from opening the relay.
      if (!allowedRequest(req, mode) || req.headers.origin !== undefined) return refuse("403 Forbidden");
      if (mode === "hosted") rateLimit("server", clientIp(req));
      await auth?.ready;
      const principal = await withDatabase(() => verifyServerKey(db, hostKey(req)));
      if (!principal) return refuse("401 Unauthorized");
      application.upgrade({ req, socket, head, principal });
    })().catch(error => {
      if (!(error instanceof RateLimitError)) logging.error(error);
      refuse(error instanceof RateLimitError ? "429 Too Many Requests" : "500 Internal Server Error");
    });
  });

  return {
    server,
    routes: routes.map(({ method, pattern, mutates }) => ({ method, pattern, mutates })),
    notify, notifyAll, withDatabase,
    startApplication: () => application?.start(),
    close: async () => {
      await application?.close();
      await agents.close();
      await cardImages.close();
      await new Promise<void>((resolve) => {
        for (const responses of listeners.values()) for (const res of responses) res.end();
        server.close(() => resolve());
        server.closeAllConnections?.();
      });
    },
  };
}
