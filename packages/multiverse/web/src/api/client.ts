import { guestMode } from "./guest-mode.ts";
import { guestMethods } from "./guest-client.ts";
import type { BlockedDeck, BoardAdmission, BoardExport, BoardRefusal, BoardStart, DropKind, GameHistoryItem, GameReplaySummary, GameRound, GameRecap, GameAdmission, GameBoard, NoBoard, GameLaunchResult, GameView, LaunchRequest, MatchGameRequest, MatchSummary, MatchView, PoolCard, GameServersView, GameServerView, GameServerStatus, HostedHumanSeat, Opponents, PassAnswer, PassRequest, PreconPicture, PreconSummary, SayAnswer, SayRequest, SeatChoice, StoredReplay } from "@multiverse/game/contracts";
import type {
  CommandMeta, Allocation, Printing, ChosenPrinting,
  Focus as ServerFocus, FocusReport,
  AgentConnection,
  uiPreferences,
  CardArt,
  accountInfo, adminInfo,
  AgentToken,
  PlaytestView, PlaytestAction, PlaytestUiPatch, RulesChoices, PlaytestReply, LeanPlaytest, TableCard, TableObject, CardFace, Zone, Row as TableRow, Mode, Phase,
  PowerProfile, PowerTargetInput, PowerAssessmentInput, BracketMapping,
  DeckState, PublicDeckState, PublicDecision, DeckToken, TokenProducer, KnownToken, TokenPrinting,
  PublicProfile, ProfileComment, ArtPrinting, Sharing,
  PublicDeckTile, PublicDeckQuery, PublicDeckSort,
  ActivityEntry, activityPage,
  CardRow,
  EngineView,
  Finding,
  DeckComparison,
  ExportOptions, ExportResult, ImportChoices, ImportDiff,
  OwnershipEvidence,
  CardDecision, LogEntry,
  ProposalView,
  DeckCategory, DeckSummary,
  DocumentEditView, ProfileView,
  MemoryView, Revision,
  Jobs,
  Currency, Store, PriceSource, PriceStatus,
  SearchPage, SearchResult, SearchSort,
  GameServerRecord, PairingDetails,
  listBlocked, moderationQueue, relations, ModerationAction,
  FeedItem, JoinState, myPlaygroups, playgroupPage, playgroupInbox, previewLink, createLink,
  CommentRefusal, commentInbox, deckComments,
} from "@mtg-ecosystem/deck-builder/contracts";
export type { KnownToken, TokenPrinting, Allocation, Printing, ChosenPrinting };
export type { PlaytestView, PlaytestAction, PlaytestUiPatch, RulesChoices, PlaytestReply, LeanPlaytest, TableCard, TableObject, CardFace, Zone, TableRow, Mode, Phase };
// Wire types come through the backend's public type-only contract. Product
// browser code never reaches private backend files or bundles their runtime;
// a contract change fails typechecking instead of failing at runtime.


export type { BoardAdmission, BoardExport, BoardRefusal, BoardStart, DropKind, GameBoard, NoBoard, Opponents };
export type { BlockedDeck, MatchSummary, MatchView, PoolCard, GameHistoryItem, GameReplaySummary, GameRound, GameRecap, GameAdmission, GameView, GameLaunchResult, LaunchRequest, GameServersView, GameServerView, GameServerStatus, PreconSummary, SeatChoice, StoredReplay };
export type { GameServerRecord, PairingDetails };
export type { Currency, Store, PriceSource, CardRow };

export type {
  PowerProfile,
  PowerTargetInput,
  PowerAssessmentInput,
  BracketMapping,
  ActivityEntry,
  CardDecision,
  DeckComparison,
  DeckCategory,
  DeckState,
  DeckToken,
  TokenProducer,
  DeckSummary,
  PublicDeckState,
  PublicDecision,
  PublicProfile,
  ProfileComment,
  ArtPrinting,
  PublicDeckTile,
  PublicDeckQuery,
  PublicDeckSort,
  Sharing,
  ExportResult,
  Finding,
  ImportChoices,
  ImportDiff,
  LogEntry,
};
export type Power = DeckState["power"];
export type Visibility = DeckState["deck"]["visibility"];
/** What the deck list draws from: the owner's composite, or a shared deck
 *  adapted by domain/readOnlyDeck.ts. List code takes this, never all of DeckState. */
export type DeckListState = Pick<DeckState, "cards" | "slots" | "tags" | "computed" | "proposals" | "log"> & {
  deck: Pick<DeckState["deck"], "id" | "category" | "format">;
};
export type { SearchSort };
export type CardData = SearchResult;
export interface SearchOptions {
  deckId?: number;
  /** In a deck, only cards within its colour identity. */
  filterIdentity?: boolean;
  /** Tokens and emblems too, first. */
  tokens?: boolean;
  sort?: SearchSort;
  limit?: number;
}
export type DeckCard = DeckState["cards"][number];
export type Slot = DeckState["slots"][number];
export type Tag = DeckState["tags"][number];
export type Computed = DeckState["computed"];
export type SlotDelta = Computed["slot_deltas"][number];
export type Proposal = ProposalView;
export type ProposalItem = Proposal["items"][number];
export type DocumentEdit = DocumentEditView;
export type Brief = DeckState["brief"];
export type Engine = EngineView;
export type Memory = MemoryView;
export type MemoryRevision = Revision;
export type Profile = ProfileView;

export interface Inbox {
  proposals: Proposal[];
  document_edits: DocumentEdit[];
  /** Decisions no agent has read yet. */
  unreviewed: number;
  /** Playgroup invites and unread mentions (contract §18.8). */
  playgroups: PlaygroupInbox;
  /** Unread comments on the viewer's decks and mentions of them (§19.3). */
  comments: CommentNotice[];
}

export interface Session {
  backdrop: CardArt | null;
  mode: "local" | "hosted";
  providers: string[];
  legal: {operator_name:string;contact_email:string}|null;
  invites_required: boolean;
  /** The owner claim (contract §17.1) is still open to a signed-out visitor. */
  claim_open: boolean;
  user: ReturnType<typeof accountInfo> | null;
  ui_request_budget?: { count: number; window_ms: number };
}

export type Blocked = ReturnType<typeof listBlocked>[number];
export type Playgroups = ReturnType<typeof myPlaygroups>;
export type Playgroup = ReturnType<typeof playgroupPage>["playgroup"];
export type PlaygroupInbox = ReturnType<typeof playgroupInbox>;
export type PlaygroupInvite = PlaygroupInbox["invites"][number];
export type PlaygroupMention = PlaygroupInbox["mentions"][number];
export type JoinPreview = ReturnType<typeof previewLink>["invite"];
export type InviteLink = ReturnType<typeof createLink>["link"];
export type { FeedItem, JoinState };
export type Relations = ReturnType<typeof relations>;
export type DeckComments = ReturnType<typeof deckComments>;
export type DeckComment = DeckComments["comments"][number];
export type CommentNotice = ReturnType<typeof commentInbox>[number];
export type { CommentRefusal };
export type ModerationQueue = ReturnType<typeof moderationQueue>;
export type { ModerationAction };
export type ReportReason = "hate" | "harassment" | "sexual" | "spam" | "other";

export interface Settings {
  has_agent_activity: boolean;
  memory_usage: Array<{ name: string; deck_id: number | null; budget: number; used: number; omitted: number }>;
  sidebar_collapsed: boolean;
  price_source: PriceSource;
  jobs: ReturnType<Jobs["status"]> | null;
  budgets: { global: number; deck: number };
  cards: { count: number; updated_at: string | null; prices: PriceStatus };
  agent: { url: string; mode: "local" | "hosted"; tokens: AgentToken[]; oauth_clients?: {client_id:string;label:string|null;last_used_at:string|null}[]; oauth_usage?: { client_id:string; label:string; last_used_at:string }[]; stdio_command?: string };
}

export type ActivityPage = ReturnType<typeof activityPage>;
export interface MemoryList {
  has_more: boolean;
  scopes: Array<{ id: number; name: string; category: DeckCategory }>;
  memories: Memory[];
  budgets: { global: number; deck: number };
  global_budget: { budget: number; used: number; omitted: number };
}

// The server's envelope rule: a response carrying a domain composite names
// it. The deck store's apply() takes `state`; pages take the rest.
export interface Envelope {
  command?: CommandMeta;
  state?: DeckState;
  inbox?: Inbox;
  profile?: Profile;
}

export { ApiError, errorWords } from "./transport.ts";
import { postGzipReplay, request } from "./transport.ts";

type StateResponse = { state: DeckState; command?: CommandMeta };
export type Outcome = "accept" | "reject";

/** The games API names a deck's revision `expected_revision`. */
const seatsBody = (seats: SeatChoice[]) => seats.map(seat => "precon" in seat ? seat : { deck_id: seat.deck_id, expected_revision: seat.revision });
const accountApi = {
  /** `server_id` names one of the owner's servers; omitted, the site's own host. */
  gameAdmission: (format: string, seats: SeatChoice[], server_id?: string, signal?: AbortSignal) => request<{ admission: GameAdmission }>("POST", "/api/games/admission", { format, seats: seatsBody(seats), ...(server_id ? { server_id } : {}) }, signal),
  launchGame: ({ format, seats, length, requestId, server, title }: LaunchRequest) => request<GameLaunchResult>("POST", "/api/games", { format, seats: seatsBody(seats), length, request_id: requestId, title, ...(server ? { server_id: server } : {}) }),
  /** The owner's match that is not over, if any. */
  openMatch: () => request<{ match: MatchView | null }>("GET", "/api/games/matches/open"),
  getMatch: (id: string) => request<{ match: MatchView }>("GET", `/api/games/matches/${id}`),
  endMatch: (id: string) => request<{ match: MatchView }>("POST", `/api/games/matches/${id}/end`, {}),
  nextMatchGame: (id: string, body: MatchGameRequest) => request<GameLaunchResult>("POST", `/api/games/matches/${id}/games`, body),
  /** What the engine refuses of a hand-built board, or that it takes it. */
  checkBoard: (board: BoardStart, server_id?: string, signal?: AbortSignal) => request<{ admission: BoardAdmission }>("POST", "/api/games/board/check", { board, ...(server_id ? { server_id } : {}) }, signal),
  /** `seats`: the playtest's seat for each of the board's; `deck_id`: the deck whose playtest it came from. */
  launchBoard: (board: BoardStart, opponents: Opponents, seats: number[], deck_id: number, request_id: string, server_id?: string, printings?: Record<string, string>) => request<GameLaunchResult<BoardAdmission>>("POST", "/api/games", { board, opponents, board_seats: seats, deck_id, request_id, printings, ...(server_id ? { server_id } : {}) }),
  /** The token facts behind these oracle ids, for the board sent to the engine. */
  knownTokens: (ids: readonly string[], signal?: AbortSignal) => request<{ tokens: Record<string, KnownToken> }>("GET", `/api/token-printings?ids=${ids.join(",")}`, undefined, signal),
  preconPictures: (id: number, signal?: AbortSignal) => request<{ cards: PreconPicture[] }>("GET", `/api/games/precons/${id}/pictures`, undefined, signal),
  listPrecons: (format: string) => request<{ precons: PreconSummary[] }>("GET", `/api/games/precons?format=${format}`),
  /** The cards live games play now (the offered server release's list); 503 until the site has it. */
  playableCards: () => request<{ sha256: string; oracle_ids: string[] }>("GET", "/api/games/playable"),
  /** The owner's decks live games admit now, by that list. */
  deckBrackets: () => request<{ id: number; revision: number; bracket: number }[]>("GET", "/api/decks/brackets"),
  playableDecks: () => request<{ sha256: string; deck_ids: number[]; blocked: BlockedDeck[] }>("GET", "/api/games/playable/decks"),
  gameHistory: () => request<{ games: GameHistoryItem[] }>("GET", "/api/games/history"),
  recap: (id: string, signal?: AbortSignal) => request<GameRecap>("GET", `/api/games/${id}/recap`, undefined, signal),
  renameGame: (id: string, title: string) => request<{ title: string | null }>("POST", `/api/games/${id}/title`, { title }),
  recordRounds: (id: string, rounds: GameRound[]) => request<{ saved: true }>("POST", `/api/games/${id}/rounds`, { rounds }),
  getReplay: (id: string, signal?: AbortSignal) => request<StoredReplay>("GET", `/api/games/${id}/replay`, undefined, signal),
  saveReplay: (id: string, pack: (startIndex?: number) => StoredReplay | null, limits: Parameters<typeof postGzipReplay>[2]) =>
    postGzipReplay<{ saved: boolean; kept?: boolean }>(`/api/games/${id}/replay`, pack, limits),
  /** Start an isolated practice game from a recorded seat-0 decision of a finished game. */
  branchGame: (id: string, cursor: string, decision_token: string, request_id: string) =>
    request<GameLaunchResult>("POST", `/api/games/${id}/branch`, { cursor, decision_token, request_id }, AbortSignal.timeout(35_000)),
  listGames: () => request<{ games: GameView[] }>("GET", "/api/games"),
  getGame: (id: string, signal?: AbortSignal) => request<{ game: GameView }>("GET", `/api/games/${id}`, undefined, signal),
  playAgain: (id: string, request_id: string) => request<GameLaunchResult>("POST", "/api/games", { again: id, request_id }),
  resumeGame: (id: string) => request<GameLaunchResult>("POST", `/api/games/${id}/resume`, {}),
  humanGameSeat: (id: string, signal?: AbortSignal) => request<HostedHumanSeat>("POST", `/api/games/${id}/seat`, {}, signal),
  /** The board of a game begun from a playtest, as it stands, and what it leaves out; the game goes on. */
  gameBoard: (id: string) => request<{ board: GameBoard }>("GET", `/api/games/${id}/board`),
  /** Why that board can't be read at this moment, or null. */
  gameBoardReady: (id: string) => request<{ not_now: NoBoard | null }>("GET", `/api/games/${id}/board/ready`),
  /** The tokens each of these cards makes. */
  tokensMadeBy: (ids: readonly string[]) => request<{ creators: Record<string, TokenPrinting[]> }>("GET", `/api/token-printings?made_by=${ids.join(",")}`),
  endGame: (id: string) => request<{ game: GameView }>("POST", `/api/games/${id}/end`, {}),
  leaveGame: (id: string) => request<{ game: GameView }>("POST", `/api/games/${id}/leave`, {}),
  passFor: (id: string, pass: PassRequest) => request<PassAnswer>("POST", `/api/games/${id}/pass`, pass),
  say: (id: string, say: SayRequest) => request<SayAnswer>("POST", `/api/games/${id}/say`, say),
  removeGame: (id: string) => request<{ removed: true }>("DELETE", `/api/games/${id}`),
  /** `id` names one report: without a note it opens it, which fixes the moment it is about. */
  reportGame: (game: string, request_id: string, note?: string) => request<{ sent: boolean }>("POST", `/api/games/${game}/report`, { request_id, ...(note === undefined ? {} : { note }) }, AbortSignal.timeout(20_000)),
  gameServers: () => request<GameServersView>("GET", "/api/games/servers"),
  pauseServer: (id: string) => request<{ paused: number }>("POST", `/api/games/servers/${id}/pause`, {}),
  restartServer: (id: string) => request<{ restarted: boolean }>("POST", `/api/games/servers/${id}/restart`, {}),
  renameServer: (id: string, name: string) => request<{ server: GameServerRecord }>("PATCH", `/api/servers/${id}`, { name }),
  removeServer: (id: string) => request<{ ok: boolean }>("DELETE", `/api/servers/${id}`),
  serverPairing: (code: string) => request<{ pairing: PairingDetails }>("POST", "/api/servers/connect/preview", { code }),
  connectServer: (code: string, name: string) => request<{ server: GameServerRecord }>("POST", "/api/servers/connect", { code, name }),
  disconnectClient: (client_id:string) => request<{ok:boolean}>("DELETE","/api/account/oauth",{client_id}),
  createGeminiClient: (redirect_uri: string) => request<{ client_id: string; client_secret: string }>("POST", "/api/settings/gemini-client", { redirect_uri }),
  session: () => request<Session>("GET","/api/session"),
  signup: (code:string, age_confirmed:boolean) => request("POST","/api/signup",{code,age_confirmed}),
  /** `next` must already be a same-origin path (routes.ts safeNext). */
  signIn: (provider:string, oauth_query:string, next = "/") => request<{url:string}>("POST","/api/auth/sign-in/social",{provider,callbackURL:location.origin + next,errorCallbackURL:location.origin + next,...(oauth_query && new URLSearchParams(oauth_query).has("sig") ? {oauth_query} : {})}),
  chooseHandle: (handle:string) => request("PATCH","/api/account/handle",{handle}),
  /** Every artwork of a card, one printing each, for a profile banner or avatar. */
  printings: (oracleId:string) => request<{ printings: ArtPrinting[] }>("GET",`/api/cards/${encodeURIComponent(oracleId)}/printings`),
  updateProfile: (body: { display_name?: string } & Partial<Record<"avatar" | "banner", { oracle_id: string; printing_id: string } | null>>) => request<ReturnType<typeof accountInfo>>("PATCH","/api/account/profile",body),
  exportAccount: () => request<unknown>("GET","/api/account/export"),
  deleteAccount: (handle:string) => request("DELETE","/api/account",{handle}),
  admin: () => request<ReturnType<typeof adminInfo> & { jobs:Settings["jobs"] }>("GET","/api/admin"),
  createInvite: () => request<{code:string}>("POST","/api/admin/invites",{}),
  enqueueJob: (job:"refresh"|"backup") => request("POST","/api/admin/jobs",{job}),
  // Community safety (contract §19): the browser only, never an agent.
  blocked: () => request<{ blocked: Blocked[] }>("GET","/api/blocks"),
  block: (handle:string) => request<{ blocked: Blocked[] }>("POST","/api/blocks",{handle}),
  unblock: (handle:string) => request<{ blocked: Blocked[] }>("DELETE",`/api/blocks/${encodeURIComponent(handle)}`),
  relations: (about: { slug: string } | { handle: string }) => request<Relations>("GET",`/api/relations?${new URLSearchParams(about)}`),
  report: (input: ({ kind: "deck"; slug: string } | { kind: "profile"; handle: string } | { kind: "post" | "playgroup" | "comment"; id: number }) & { reason: ReportReason; note: string }) => request<{ reported: true }>("POST","/api/reports",input),
  // Playgroups (contract §18.8): the browser only, never an agent.
  playgroups: () => request<Playgroups>("GET","/api/playgroups"),
  createPlaygroup: (name: string, banner_oracle_id: string | null) => request<{ id: number }>("POST","/api/playgroups",{ name, banner_oracle_id }),
  playgroup: (id: number) => request<{ playgroup: Playgroup }>("GET",`/api/playgroups/${id}`),
  updatePlaygroup: (id: number, patch: { name?: string; banner_oracle_id?: string | null; links_off?: boolean }) => request("PATCH",`/api/playgroups/${id}`,patch),
  leavePlaygroup: (id: number) => request("POST",`/api/playgroups/${id}/leave`,{}),
  removeMember: (id: number, handle: string) => request("DELETE",`/api/playgroups/${id}/members/${encodeURIComponent(handle)}`),
  createInviteLink: (id: number, days: number, uses: number) => request<{ link: InviteLink }>("POST",`/api/playgroups/${id}/links`,{ days, uses }),
  inviteToPlaygroup: (id: number, handle: string) => request<{ invited: true }>("POST",`/api/playgroups/${id}/invites`,{ handle }),
  answerPlaygroupInvite: (inviteId: number, join: boolean) => request<{ playgroup_id: number | null }>("POST",`/api/playgroups/invites/${inviteId}`,{ join }),
  post: (id: number, body: string) => request<{ id: number }>("POST",`/api/playgroups/${id}/posts`,{ body }),
  deletePost: (postId: number) => request("DELETE",`/api/playgroups/posts/${postId}`),
  markMentionsSeen: (at: { playgroup_id: number } | { post_id: number }) => request("POST","/api/playgroups/mentions/seen",at),
  // Deck comments and suggestions (contract §19.1, §19.3): the browser only, never an agent.
  comments: (slug: string) => request<DeckComments>("GET",`/api/public/decks/${encodeURIComponent(slug)}/comments`),
  comment: (slug: string, body: string) => request<{ id: number }>("POST",`/api/public/decks/${encodeURIComponent(slug)}/comments`,{ body }),
  setCommentsOff: (slug: string, off: boolean) => request<{ off: boolean }>("PATCH",`/api/public/decks/${encodeURIComponent(slug)}/comments`,{ off }),
  deleteComment: (id: number) => request("DELETE",`/api/comments/${id}`),
  markCommentsSeen: (at: { slug: string } | { comment_id: number }) => request("POST","/api/comments/seen",at),
  suggest: (slug: string, input: { note: string; changes: Array<{ add?: string; cut?: string; reason?: string }> }) => request<{ ok: true }>("POST",`/api/public/decks/${encodeURIComponent(slug)}/suggestions`,input),
  moderationQueue: () => request<ModerationQueue>("GET","/api/admin/reports"),
  moderate: (id:number, action:ModerationAction, reason:string) => request<ModerationQueue>("POST",`/api/admin/reports/${id}`,{action,reason}),
  paperPrintings: (oracleId: string) => request<{ currency: Currency; printings: Printing[] }>("GET", `/api/cards/${oracleId}/paper-printings`),
  tableCard: (oracleId: string) => request<{ card: TableCard }>("GET", `/api/cards/${oracleId}/table`),
  /** With the table this tab holds, an unchanged one is not sent again. */
  getPlaytest: (deckId: number, held?: { id: string; version: number }) =>
    request<{ playtest: PlaytestView | null } | { playtest_held: { id: string; version: number } }>("GET",
      `/api/decks/${deckId}/playtest${held ? `?held=${encodeURIComponent(`${held.id}:${held.version}`)}` : ""}`),
  startPlaytest: (deckId: number, mode: Mode, previous?: PlaytestView, replace = false) => request<{ playtest: PlaytestView }>("POST", `/api/decks/${deckId}/playtest`, { mode, replace, session_id: previous?.session.id, expected_version: previous?.session.version }),
  // A write answers with its change from the table it was sent against, or
  // the whole table when only that says it exactly.
  playtestAction: (deckId: number, sessionId: string, version: number, action: PlaytestAction) => request<PlaytestReply>("POST", `/api/decks/${deckId}/playtest/actions`, { session_id: sessionId, expected_version: version, action }),
  playtestUi: (deckId: number, sessionId: string, version: number, ui: PlaytestUiPatch) => request<PlaytestReply>("PATCH", `/api/decks/${deckId}/playtest/ui`, { session_id: sessionId, expected_version: version, ui }),
  playtestObservation: (deckId: number, input: { session_id: string; request_id: string; text: string; oracle_id: string | null; deck_revision?: number }) => request<{ memory: Memory }>("POST", `/api/decks/${deckId}/playtest/observations`, input),

  // ---------- decks ----------
  listDecks: () => request<DeckSummary[]>("GET", "/api/decks"),
  /** With `commander`, the deck starts with that card as its commander. */
  createDeck: (name: string, format: string, category: DeckCategory = "theorycrafted", commander?: string) =>
    request<StateResponse>("POST", "/api/decks", { name, format, category, ...(commander ? { commander } : {}) }),
  getDeck: (id: number, signal?: AbortSignal) => request<StateResponse>("GET", `/api/decks/${id}`, undefined, signal),
  renameDeck: (id: number, name: string) => request<StateResponse>("PATCH", `/api/decks/${id}`, { name }),
  setDeckCategory: (id: number, category: DeckCategory) =>
    request<StateResponse>("PATCH", `/api/decks/${id}`, { category }),
  setDeckFormat: (id: number, format: string) =>
    request<StateResponse>("PATCH", `/api/decks/${id}`, { format }),
  /** The card whose art stands for a deck without commanders. */
  setDeckCover: (id: number, cover_oracle_id: string) =>
    request<StateResponse>("PATCH", `/api/decks/${id}`, { cover_oracle_id }),
  setDeckParent: (id: number, parentId: number | null) =>
    request<StateResponse>("PATCH", `/api/decks/${id}`, { parent_id: parentId }),
  deleteDeck: (id: number) => request<{ ok: true }>("DELETE", `/api/decks/${id}`),
  forkDeck: (id: number, name: string) => request<StateResponse>("POST", `/api/decks/${id}/fork`, { name }),
  compareDecks: (id: number, other?: number) =>
    request<DeckComparison>("GET", `/api/decks/${id}/compare${other ? `?other=${other}` : ""}`),

  // ---------- sharing (contract §18) ----------
  setSharing: (deckId: number, patch: { visibility?: Visibility; publish_decisions?: boolean }) =>
    request<StateResponse>("PATCH", `/api/decks/${deckId}/sharing`, patch),
  hideLogEntry: (deckId: number, logId: number, hidden: boolean) =>
    request<StateResponse>("PATCH", `/api/decks/${deckId}/log/${logId}`, { hidden }),
  publicDeck: (slug: string) => request<{ deck: PublicDeckState }>("GET", `/api/public/decks/${encodeURIComponent(slug)}`),
  publicExport: (slug: string, opts: { printings?: boolean; categories?: boolean; includeMaybe?: boolean } = {}) => {
    const params = new URLSearchParams();
    if (opts.categories === false) params.set("categories", "off");
    if (opts.printings === false) params.set("printings", "off");
    if (opts.includeMaybe) params.set("include_maybe", "on");
    return request<{ name: string; text: string; card_count: number; line_count: number }>("GET", `/api/public/decks/${encodeURIComponent(slug)}/export?${params}`);
  },
  publicProfile: (handle: string) => request<{ profile: PublicProfile }>("GET", `/api/public/users/${encodeURIComponent(handle)}`),
  forkShared: (slug: string, name: string) => request<StateResponse>("POST", `/api/public/decks/${encodeURIComponent(slug)}/fork`, { name }),
  compareShared: (deckId: number, slug: string) =>
    request<DeckComparison>("GET", `/api/decks/${deckId}/compare?${new URLSearchParams({ slug })}`),

  // ---------- cards in a deck ----------
  addCard: (deckId: number, oracleId: string, opts: { slotId?: number | null; secondarySlotIds?: number[]; role?: DeckCard["role"]; maybe?: boolean; side?: number } = {}) =>
    request<StateResponse>("POST", `/api/decks/${deckId}/cards`, {
      oracle_id: oracleId,
      slot_id: opts.slotId ?? null,
      secondary_slot_ids: opts.secondarySlotIds,
      role: opts.role,
      maybe: opts.maybe,
      side: opts.side,
    }),
  updateCard: (
    deckId: number,
    oracleId: string,
    patch: Partial<{
      printings: Allocation[];
      side_printings: Allocation[];
      slot_id: number | null;
      secondary_slot_ids: number[];
      role: DeckCard["role"];
      quantity: number;
      /** Copies in the sideboard. Changing both counts moves copies between them. */
      side: number;
      /** The card counts this change was computed from; rejected with 409 if they differ. */
      expected: { quantity: number; side: number; maybe?: boolean };
      tag_ids: number[];
      /** true parks the card on the maybe list; false promotes it into the deck. */
      maybe: boolean;
    }>,
  ) => request<StateResponse>("PATCH", `/api/decks/${deckId}/cards/${oracleId}`, patch),
  removeCard: (deckId: number, oracleId: string, expected: { quantity: number; side: number; maybe?: boolean }) =>
    request<StateResponse>("DELETE", `/api/decks/${deckId}/cards/${oracleId}`, { expected }),
  cardHistory: (deckId: number, oracleId: string) =>
    request<{ decisions: CardDecision[]; memories: Memory[]; ownership: OwnershipEvidence[] }>(
      "GET",
      `/api/decks/${deckId}/cards/${oracleId}/history`,
    ),

  // ---------- slots and tags ----------
  createSlot: (deckId: number, name: string, min: number | null, max: number | null) =>
    request<StateResponse>("POST", `/api/decks/${deckId}/slots`, { name, target_min: min, target_max: max }),
  updateSlot: (
    deckId: number,
    slotId: number,
    patch: Partial<{ name: string; target_min: number | null; target_max: number | null }>,
  ) => request<StateResponse>("PATCH", `/api/decks/${deckId}/slots/${slotId}`, patch),
  deleteSlot: (deckId: number, slotId: number) =>
    request<StateResponse>("DELETE", `/api/decks/${deckId}/slots/${slotId}`),
  createTag: (deckId: number, name: string) =>
    request<StateResponse>("POST", `/api/decks/${deckId}/tags`, { name }),
  renameTag: (deckId: number, tagId: number, name: string) =>
    request<StateResponse>("PATCH", `/api/decks/${deckId}/tags/${tagId}`, { name }),
  deleteTag: (deckId: number, tagId: number) =>
    request<StateResponse>("DELETE", `/api/decks/${deckId}/tags/${tagId}`),

  // ---------- decisions (contract §8) ----------
  getInbox: () => request<Inbox>("GET", "/api/inbox"),
  proposalHistory: () => request<{ proposals: Proposal[]; document_edits: DocumentEdit[] }>("GET", "/api/proposal-history"),
  /** Every kept and skipped change of one review, applied as one act. */
  applyReview: (deckId: number, expectedRevision: number, decisions: Array<{ item_id: number; keep: boolean; reason?: string }>) =>
    request<StateResponse & { inbox: Inbox; log_ids: number[] }>("POST", `/api/decks/${deckId}/review`, { expected_revision: expectedRevision, decisions }),
  /** Undoes a whole review: its changes wait on the owner again. */
  undoReview: (deckId: number, logIds: number[]) =>
    request<StateResponse & { inbox: Inbox; skipped: string[] }>("POST", `/api/decks/${deckId}/review/undo`, { log_ids: logIds }),
  ruleDocumentEdit: (editId: number, outcome: Outcome, reason = "", options: { expected_revision?: number; acknowledge_stale?: boolean; expected_documents?: Record<string, string> } = {}) =>
    request<Envelope & { inbox: Inbox }>("POST", `/api/document-edits/${editId}/rule`, { outcome, reason, ...options }),
  undo: (deckId: number, logId: number) =>
    request<StateResponse & { inbox: Inbox; skipped: string[] }>("POST", `/api/decks/${deckId}/log/${logId}/undo`),

  // ---------- documents (contract §6) ----------
  updateBrief: (deckId: number, field: "thesis" | "constraints_md", value: string, original: string) =>
    request<StateResponse>("PUT", `/api/decks/${deckId}/brief`, { [field]: value, expected: { [field]: original } }),
  setEngine: (deckId: number, name: string, description: string, pieces: Array<{ oracle_id: string }>) =>
    request<StateResponse>("POST", `/api/decks/${deckId}/engines`, { name, description, pieces }),
  removeEngine: (deckId: number, engineId: number) =>
    request<StateResponse>("DELETE", `/api/decks/${deckId}/engines/${engineId}`),
  getProfile: () => request<{ profile: Profile }>("GET", "/api/profile"),
  setProfile: (bodyMd: string) => request<{ profile: Profile }>("PUT", "/api/profile", { body_md: bodyMd }),

  // ---------- deck power (contract §5.7) ----------
  setPowerTarget: (deckId: number, target: PowerTargetInput | null) =>
    request<{ state: DeckState }>("PUT", `/api/decks/${deckId}/power/target`, { target }),
  assessPower: (deckId: number, assessment: PowerAssessmentInput) =>
    request<{ state: DeckState; assessment_id: number }>("POST", `/api/decks/${deckId}/power/assessments`, assessment),

  // ---------- memories (contract §7.5) ----------
  /** `before_id` with `before_revised_at` (the last row of the previous page) continues a listing. */
  listMemories: (q: { scope?: string; deck?: number; card?: string; q?: string; before_id?: number; before_revised_at?: string; basis?: "stated" | "inferred"; status?: string } = {}) => {
    const params = new URLSearchParams();
    for (const [k, v] of Object.entries(q)) if (v !== undefined && v !== "") params.set(k, String(v));
    return request<MemoryList>("GET", `/api/memories?${params}`);
  },
  /** The active memories a deck's card rows mark (contract §7): the deck's own
   *  and the global ones, every page. The list endpoint caps a response at 100
   *  and has no "this deck or global" filter, so this asks for each scope in
   *  parallel and follows has_more. */
  deckMemories: async (deckId: number): Promise<Memory[]> => {
    const fetchScope = async (scope: { deck: number } | { scope: "global" }) => {
      const rows: Memory[] = [];
      let before: { before_id: number; before_revised_at: string } | {} = {};
      for (let more = true; more; ) {
        const page = await accountApi.listMemories({ ...scope, ...before });
        rows.push(...page.memories);
        const last = page.memories.at(-1);
        more = page.has_more && !!last;
        if (last) before = { before_id: last.id, before_revised_at: last.revised_at };
      }
      return rows;
    };
    const [deckRows, globalRows] = await Promise.all([
      fetchScope({ deck: deckId }),
      fetchScope({ scope: "global" }),
    ]);
    const byId = new Map<number, Memory>();
    for (const m of deckRows) byId.set(m.id, m);
    for (const m of globalRows) byId.set(m.id, m);
    return [...byId.values()];
  },
  addMemory: (input: { text: string; scope: "global" | "deck"; deck_id?: number | null }) =>
    request<{ memory: Memory }>("POST", "/api/memories", input),
  reviseMemory: (id: number, revision: MemoryRevision) =>
    request<{ memory: Memory }>("PATCH", `/api/memories/${id}`, revision),

  // ---------- activity, stats, focus, settings ----------
  latestActivity: () => request<ActivityEntry | null>("GET", "/api/activity/latest"),
  /** Keyset pages of 100: `before_id` is the previous page's last id; `actor` filters before paging. */
  listActivity: (q: { before_id?: number; actor?: string } = {}) => {
    const params = new URLSearchParams();
    if (q.before_id !== undefined) params.set("before_id", String(q.before_id));
    if (q.actor) params.set("actor", q.actor);
    return request<ActivityPage>("GET", `/api/activity?${params}`);
  },
  createSample: () => request<{ state: DeckState; missing: string[] }>("POST", "/api/demo"),
  getFocus: () => request<{ focus: ServerFocus | null }>("GET", "/api/focus"),
  setFocus: (deckId: number | null, selected: string[] = [], report?: FocusReport) =>
    request<{ accepted: boolean; focus: ServerFocus | null }>("PUT", "/api/focus", { deck_id: deckId, selected, ...report }),
  clearFocusOnExit: (report: FocusReport) => navigator.sendBeacon("/api/focus", new Blob([JSON.stringify({ deck_id: null, ...report })], { type: "application/json" })),
  agentConnections: () => request<AgentConnection[]>("GET", "/api/agents"),
  getPreferences: () => request<ReturnType<typeof uiPreferences>>("GET", "/api/preferences"),
  saveTableLook: (look: { deck_id?: number; mat?: string; intensity?: number; dice?: string; sleeve?: string | SleeveChoice }) => request<ReturnType<typeof uiPreferences>["table_look"]>("PUT", "/api/preferences/table", look),
  changeSleeves: (item: SleeveDesign | { remove: string }) => request<{ ok: boolean }>("POST", "/api/preferences/sleeves", item),
  saveDeckLayout: (layout: DeckLayout) => request<DeckLayout>("PUT", "/api/preferences/folders", layout),
  getSettings: () => request<Settings>("GET", "/api/settings"),
  updateSettings: (patch: { sidebar_collapsed?: boolean; price_source?: PriceSource; budgets?: { global?: number; deck?: number } }) =>
    request<Settings>("PUT", "/api/settings", patch),
  createToken: (label: string) => request<{ token: string; credential: AgentToken }>("POST", "/api/settings/tokens", { label }),
  revokeToken: (id: number) => request<{ ok: true }>("DELETE", `/api/settings/tokens/${id}`),
  refreshCards: () => request<Settings>("POST", "/api/cards/refresh"),

  // ---------- Archidekt interop (contract §12) ----------
  exportDeck: (deckId: number, opts: ExportOptions = {}) => {
    const params = new URLSearchParams();
    if (opts.categories === false) params.set("categories", "off");
    if (opts.oracleIds !== undefined) params.set("oracle_ids", opts.oracleIds.join(","));
    if (opts.printings === false) params.set("printings", "off");
    if (opts.includeMaybe) params.set("include_maybe", "on");
    return request<ExportResult>("GET", `/api/decks/${deckId}/export?${params}`);
  },
  /** `format` is a new deck's; one already made has its own. */
  previewImport: (deckId: number | null, format: string, text: string, choices?: ImportChoices, signal?: AbortSignal) =>
    request<ImportDiff>("POST", deckId === null ? "/api/decks/import/preview" : `/api/decks/${deckId}/import/preview`, { text, choices, format }, signal),
  /** `revision` is the previewed deck's; a deck changed since refuses (409). */
  importList: (deckId: number, text: string, revision: number, note?: string, choices?: ImportChoices) =>
    request<{
      import: {
        applied: { added: number; cut: number; quantity_changed: number; role_changed: number; shortlisted: number };
        log_id: number | null;
        diff: ImportDiff;
      };
      state: DeckState;
    }>("POST", `/api/decks/${deckId}/import`, { text, note, choices, expected_revision: revision }),

  // ---------- card search ----------
  resolveCard: (name: string) =>
    request<{ matches: CardRow[]; suggestions: string[] }>("GET", `/api/resolve?${new URLSearchParams({ name })}`),
  /** With `tokens`, tokens and emblems that match come first. */
  search: (q: string, { deckId, filterIdentity = true, tokens = false, sort = "match", limit = 30 }: SearchOptions = {}, signal?: AbortSignal) => {
    const params = new URLSearchParams({ q, sort, limit: String(limit) });
    if (deckId !== undefined) params.set("deck", String(deckId));
    if (!filterIdentity) params.set("filter", "off");
    if (tokens) params.set("tokens", "on");
    return request<SearchPage>("GET", `/api/search?${params}`, undefined, signal);
  },
};
export type SleeveDesign = ReturnType<typeof uiPreferences>["sleeve_designs"][number];
export type SleeveChoice = { design_id: string } | { paint: SleeveDesign["background"] };
export type DeckLayout = ReturnType<typeof uiPreferences>["deck_layout"];

export type AccountApi = typeof accountApi;
const local = guestMethods(accountApi);
export const api: AccountApi = { ...accountApi };
for (const name of Object.keys(local) as (keyof typeof local)[]) {
  Object.defineProperty(api, name, { get: () => guestMode ? local[name] : accountApi[name] });
}
