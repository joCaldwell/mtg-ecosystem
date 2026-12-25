// Playing with friends, §18.9. Membership and consent are checked inside the
// same SQL transaction as the change they authorize.
import { randomBytes } from "node:crypto";
import { requireActor, requireUi, type Actor } from "./actor.ts";
import type { ApplicationExtension, FrozenLobby, LobbyPort } from "./application.ts";
import { afterCommit, withTransaction } from "./db.ts";
import { ServiceError } from "./errors.ts";
import { LINK_CODE, newLinkCode } from "./playgroups.ts";
import { avatar } from "./profile-art.ts";
import { blockedEitherWay, isAdmin, requireWritable, spendAction, type Standing } from "./safety.ts";
import { requireOwnedServer } from "./servers.ts";
import type { Database } from "./sqlite.ts";
import { LOBBY_ROUTES, type DeckChoice, type LobbyPreview, type LobbyProblem, type LobbyView } from "./together.ts";

const gone = () => new ServiceError("This table is no longer available.", 404);
const ID = /^[a-f0-9]{32}$/, REQUEST = /^[A-Za-z0-9_-]{16,128}$/;

type Body = Record<string, unknown>;
function whole(value: unknown, name: string, min: number): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < min) throw new ServiceError(`${name} must be a whole number from ${min}`);
  return value;
}
function text(value: unknown, shape: RegExp, problem: string): string {
  if (typeof value !== "string" || !shape.test(value)) throw new ServiceError(problem);
  return value;
}
const revision = (body: Body) => whole(body.revision, "revision", 0);
function playerCount(value: unknown) {
  const players = whole(value, "players", 2);
  if (players > 6) throw new ServiceError("Choose two to six players.");
  return players;
}

// A real player masks the configured bot. Leaving, removal, a ban or a block
// all uncover that same bot without a second change to the lineup.
type Bots = Record<number, DeckChoice>;
const lineup = (lobby: Lobby): Bots => JSON.parse(lobby.bots);

function botDeck(tables: Tables, owner: number, server: string, body: Body): DeckChoice {
  if ("precon" in body && !("deck_id" in body)) {
    const precon = whole(body.precon, "precon", 1);
    if (tables?.precon(precon)) return { precon };
  } else if (!("precon" in body)) {
    const choice = { deck_id: whole(body.deck_id, "deck", 1), revision: whole(body.deck_revision, "deck revision", 0) };
    const deck = tables?.deck?.(owner, server, choice);
    if (deck && deck.check.state !== "changed" && deck.check.state !== "blocked") return choice;
  }
  throw new ServiceError("Choose a playable deck for this bot.");
}

/** Validate only the new seats. A resize never silently changes a retained bot. */
function addedBots(tables: Tables, owner: number, server: string, raw: unknown, first: number, players: number): Bots {
  const bots: Bots = {};
  if (raw === undefined) return bots;
  if (!Array.isArray(raw) || raw.length > 5) throw new ServiceError("Choose up to five bots.");
  for (const entry of raw) {
    const seat = whole(entry?.seat, "seat", first);
    if (seat >= players || bots[seat]) throw new ServiceError("Choose a different seat for each bot.");
    bots[seat] = botDeck(tables, owner, server, entry);
  }
  return bots;
}

const DAY = 86_400_000, START_TTL = 120_000;
const changed = () => new ServiceError("The table changed. Check the seats and decks again.", 409);
type Lobby = {
  id: string; user_id: number; server_id: string; server: string; players: number; bots: string;
  state: LobbyView["state"]; revision: number; starting_revision: number | null;
  code: string | null; code_expires_at: number | null; game_id: string | null;
  used_at: number; problem: string | null;
};
type Person = { seat: number; user_id: number; handle: string; standing: Standing; precon: number | null; ready_for: number | null };
type Notify = (user: number) => void;
type Tables = ApplicationExtension["tables"];
const SELECT = `SELECT l.*, s.name AS server FROM game_lobbies l
  JOIN game_servers s ON s.id = l.server_id AND s.user_id = l.user_id`;

function find(db: Database, id: string) {
  return db.prepare(`${SELECT} WHERE l.id = ?`).get(id) as Lobby | undefined;
}
function people(db: Database, id: string) {
  return db.prepare(`SELECT s.seat, s.user_id, u.handle, u.standing, s.precon, s.ready_for
    FROM lobby_seats s JOIN users u ON u.id = s.user_id
    WHERE s.lobby_id = ? AND u.deleted_at IS NULL ORDER BY s.seat`).all(id) as Person[];
}
function caller(db: Database, actor: Actor, id: string) {
  requireUi(actor, "play with friends");
  const seat = db.prepare(`SELECT s.seat FROM lobby_seats s JOIN users u ON u.id = s.user_id
    JOIN game_lobbies l ON l.id = s.lobby_id
    WHERE s.lobby_id = ? AND s.user_id = ? AND (s.seat = 0) = (s.user_id = l.user_id) AND u.deleted_at IS NULL AND u.standing <> 'banned'`).get(id, actor.user_id);
  return !seat ? null : seat.seat === 0 ? "host" : "guest";
}
function tell(db: Database, id: string, notify: Notify, departed?: number) {
  const users = people(db, id).map(p => p.user_id);
  if (departed !== undefined) users.push(departed);
  afterCommit(db, () => { for (const user of users) notify(user); });
}
function close(db: Database, id: string) {
  db.prepare(`UPDATE game_lobbies SET state='closed', code=NULL, code_expires_at=NULL, starting_revision=NULL,
    revision=revision+1, problem=NULL WHERE id=?`).run(id);
}

// Leaving or a block may have changed revision during admission. Only the
// start identified by starting_revision is allowed to release that reservation.
function reopen(db: Database, id: string, now: number, problem?: LobbyProblem) {
  db.prepare(`UPDATE game_lobbies SET state='open', starting_revision=NULL, game_id=NULL,
    revision=revision+(state='playing'), problem=?, used_at=?, code=?, code_expires_at=? WHERE id=?`)
    .run(problem ? JSON.stringify(problem) : null, now, newLinkCode(), now + DAY, id);
}

function recover(db: Database, lobby: Lobby, now: number, notify: Notify): Lobby {
  if (lobby.state === "starting" && lobby.used_at <= now - START_TTL) reopen(db, lobby.id, now, { kind: "failed" });
  // Deleting the game can clear its foreign key before ended() reaches the lobby.
  else if (lobby.state === "playing" && lobby.game_id === null) reopen(db, lobby.id, now);
  else if (lobby.state === "open" && lobby.used_at <= now - DAY) close(db, lobby.id);
  else return lobby;
  tell(db, lobby.id, notify);
  return find(db, lobby.id)!;
}

function reserved(db: Database, users: readonly number[], except?: string) {
  return db.prepare(`SELECT DISTINCT s.user_id FROM lobby_seats s JOIN game_lobbies l ON l.id = s.lobby_id
    WHERE s.user_id IN (SELECT value FROM json_each(?)) AND l.state='starting' AND l.used_at > ? AND l.id <> ?`)
    .all(JSON.stringify(users), Date.now() - START_TTL, except ?? "").map(row => Number(row.user_id));
}

function checkStart(db: Database, lobby: Lobby, revision: number): FrozenLobby | { problem: LobbyProblem } {
  if (lobby.revision !== revision) return { problem: { kind: "changed" } };
  const members = people(db, lobby.id);
  if (members[0]?.seat !== 0 || members[0].user_id !== lobby.user_id || members.some(m => m.seat >= lobby.players))
    return { problem: { kind: "changed" } };
  const busy = reserved(db, members.map(p => p.user_id), lobby.id);
  const seats: FrozenLobby["seats"][number][] = [];
  const bots = lineup(lobby);
  for (let seat = 0; seat < lobby.players; seat++) {
    const member = members.find(m => m.seat === seat);
    if (!member) {
      if (!bots[seat]) return { problem: { kind: "empty_seat", seat } };
      seats.push({ seat, bot: true, deck: bots[seat] });
      continue;
    }
    const { user_id, handle, standing, precon, ready_for } = member;
    if (members.some(m => m.seat < seat && blockedEitherWay(db, m.user_id, user_id))) return { problem: { kind: "not_allowed" } };
    if (standing !== "active") return { problem: { kind: "not_allowed", seat } };
    if (precon === null) return { problem: { kind: "no_deck", seat } };
    if (ready_for !== revision) return { problem: { kind: "not_ready", seat } };
    if (busy.includes(user_id)) return { problem: { kind: "busy", seat } };
    seats.push({ seat, user_id, handle, deck: { precon } });
  }
  return { server_id: lobby.server_id, seats };
}

/** Synchronous calls made inside the game coordinator's transaction. */
export function lobbyPort(db: Database, notify: Notify = () => {}): LobbyPort {
  return {
    caller: (actor, id) => caller(db, actor, id),
    busy: users => reserved(db, users),
    freeze(actor, id, revision) {
      const row = find(db, id);
      if (!row || row.user_id !== actor.user_id || caller(db, actor, id) !== "host") throw gone();
      const now = Date.now(), lobby = recover(db, row, now, notify);
      if (lobby.state !== "open") return { problem: { kind: "not_open" } };
      const frozen = checkStart(db, lobby, revision);
      if ("problem" in frozen) return frozen;
      db.prepare(`UPDATE game_lobbies SET state='starting', starting_revision=revision, used_at=?,
        code=NULL, code_expires_at=NULL, problem=NULL WHERE id=?`).run(now, id);
      tell(db, id, notify);
      return frozen;
    },
    commit(id, revision, game) {
      const lobby = find(db, id), now = Date.now();
      if (!lobby || lobby.state !== "starting" || lobby.starting_revision !== revision ||
          lobby.used_at <= now - START_TTL || "problem" in checkStart(db, lobby, revision)) throw changed();
      db.prepare("UPDATE game_lobbies SET state='playing', starting_revision=NULL, game_id=?, used_at=? WHERE id=?").run(game, now, id);
      tell(db, id, notify);
    },
    release(id, revision, problem) {
      const row = find(db, id);
      if (row?.state !== "starting" || row.starting_revision !== revision) return;
      reopen(db, id, Date.now(), problem);
      tell(db, id, notify);
    },
    ended(game) {
      const row = db.prepare("SELECT id FROM game_lobbies WHERE game_id=? AND state='playing'").get(game);
      if (!row) return;
      const id = String(row.id);
      reopen(db, id, Date.now());
      tell(db, id, notify);
    },
  };
}

type Channel = { tables: Tables; seen: Map<string, number>; notify: Notify; guessed(): void };

function view(db: Database, lobby: Lobby, actor: Actor, { tables, seen }: Channel): LobbyView {
  const members = people(db, lobby.id);
  const you = members.find(m => m.user_id === actor.user_id);
  if (!you) throw gone();
  // Presence is specific to this table, never the account's activity elsewhere.
  const now = Date.now();
  for (const [key, until] of seen) if (until <= now) seen.delete(key);
  if (lobby.state !== "closed") seen.set(`${lobby.id}:${actor.user_id}`, now + 30_000);
  const bots = lineup(lobby);
  const status = tables?.serverStatus(lobby.server_id) ?? "offline";
  const problems: LobbyProblem[] = lobby.problem ? [JSON.parse(lobby.problem)] : [];
  if (status !== "online") problems.push({ kind: status === "offline" ? "server_offline" : "update_required" });
  return {
    id: lobby.id, state: lobby.state, revision: lobby.revision, you: you.seat,
    ...(you.seat === 0 && lobby.code && { code: lobby.code, code_expires_at: lobby.code_expires_at! }),
    // Leaving the game keeps the lobby place, but the lobby must no longer open that seat.
    ...(lobby.game_id && db.prepare("SELECT 1 FROM game_grants WHERE game_id=? AND user_id=?")
      .get(lobby.game_id, actor.user_id) && { game_id: lobby.game_id }),
    server: { name: lobby.server, online: status === "online" }, problems,
    seats: Array.from({ length: lobby.players }, (_, seat) => {
      const member = members.find(m => m.seat === seat);
      if (!member && bots[seat]) {
        const choice = bots[seat];
        const checked = tables?.deck?.(lobby.user_id, lobby.server_id, choice);
        const deck = checked?.check.state === "changed" ? null : checked?.shown ?? ("precon" in choice ? tables?.precon(choice.precon) : null) ?? null;
        return { seat, host: false, person: null, bot: true, deck, ready: true,
          works: !!deck && checked?.works !== false };
      }
      const person = member ? { handle: member.handle, art: avatar(db, member.user_id), online: lobby.state !== "closed" && seen.has(`${lobby.id}:${member.user_id}`) } : null;
      const deck = member?.precon ? tables?.precon(member.precon) ?? null : null;
      return { seat, host: seat === 0, person, deck, ready: member?.ready_for === lobby.revision };
    }),
  };
}

function create(db: Database, actor: Actor, body: Body, now: number, tables: Tables) {
  if (!isAdmin(db, actor)) throw gone();
  const server_id = text(body.server_id, ID, "Choose one of your servers");
  const request_id = text(body.request_id, REQUEST, "Use a stable request ID (16–128 letters, numbers, _ or -)");
  const players = playerCount(body.players);
  const prior = db.prepare(`${SELECT} WHERE l.user_id=? AND l.request_id=?`).get(actor.user_id, request_id) as Lobby | undefined;
  if (prior) {
    if (prior.server_id !== server_id) throw changed();
    return prior;
  }
  requireOwnedServer(db, actor, server_id);
  const bots = addedBots(tables, actor.user_id, server_id, body.bots, 1, players);
  spendAction(db, actor, "link", now);
  const id = randomBytes(16).toString("hex");
  db.prepare(`INSERT INTO game_lobbies (id,user_id,server_id,players,request_id,used_at,code,code_expires_at,bots)
    VALUES (?,?,?,?,?,?,?,?,?)`).run(id, actor.user_id, server_id, players, request_id, now, newLinkCode(), now + DAY, JSON.stringify(bots));
  db.prepare("INSERT INTO lobby_seats(lobby_id,seat,user_id) VALUES (?,0,?)").run(id, actor.user_id);
  return find(db, id)!;
}

/** A signed-out preview never names a guest. A known caller cannot use a
 * replacement code to get around removal or a block in either direction. */
function invite(db: Database, actor: Actor | null, code: unknown, now: number, channel: Channel) {
  const row = typeof code === "string" && LINK_CODE.test(code)
    ? db.prepare(`${SELECT} WHERE l.code=?`).get(code) as Lobby | undefined : undefined;
  if (!row) { channel.guessed(); throw gone(); }
  const members = people(db, row.id);
  const expired = row.state !== "open" || !row.code_expires_at || row.code_expires_at <= now || row.used_at <= now - DAY ||
    !!actor && (members.some(p => blockedEitherWay(db, actor.user_id, p.user_id)) ||
      !!db.prepare("SELECT 1 FROM lobby_removed WHERE lobby_id=? AND user_id=?").get(row.id, actor.user_id));
  return { row, members, expired };
}

function preview(db: Database, actor: Actor | null, code: string, now: number, channel: Channel): LobbyPreview {
  const { row, members, expired } = invite(db, actor, code, now, channel);
  const host = members[0];
  if (!host || host.seat !== 0) throw gone();
  const art = host.precon ? channel.tables?.precon(host.precon)?.art[0] : null;
  const bots = Object.keys(lineup(row)).filter(seat => !members.some(m => m.seat === Number(seat))).length;
  return { host: { handle: host.handle, art: art ?? avatar(db, row.user_id) },
    players: row.players, bots, taken: members.length, state: expired ? "expired" : members.length === row.players ? "full" : "open" };
}

function join(db: Database, actor: Actor, body: Body, now: number, channel: Channel) {
  const { row, members, expired } = invite(db, actor, body.code, now, channel);
  if (expired || members[0]?.seat !== 0) throw gone();
  if (members.some(m => m.user_id === actor.user_id)) return row;
  if (members.length >= row.players) throw new ServiceError("The table is full.", 409);
  const bots = lineup(row);
  const free = Array.from({ length: row.players }, (_, i) => i).filter(i => !members.some(m => m.seat === i));
  const seat = free.find(i => !bots[i]) ?? free.at(-1)!;
  db.prepare("INSERT INTO lobby_seats(lobby_id, seat, user_id) VALUES (?,?,?)").run(row.id, seat, actor.user_id);
  db.prepare("UPDATE game_lobbies SET used_at=?, problem=NULL WHERE id=?").run(now, row.id);
  tell(db, row.id, channel.notify);
  return find(db, row.id)!;
}

type Action = Exclude<keyof typeof LOBBY_ROUTES, "preview" | "create" | "join" | "read">;
function update(db: Database, actor: Actor, lobby: Lobby, action: Action, body: Body, now: number, channel: Channel) {
  const { id } = lobby;
  const leaving = action === "leave" || action === "close";
  if (lobby.state !== "open" && !(leaving && lobby.state === "starting")) throw changed();
  if (action !== "link" && action !== "close" && revision(body) !== lobby.revision) throw changed();
  let departed: number | undefined;
  if (action === "close" || action === "leave" && lobby.user_id === actor.user_id) {
    close(db, id);
  } else if (action === "remove" || action === "leave") {
    const guest = people(db, id).find(m => m.seat > 0 && (action === "leave" ? m.user_id === actor.user_id : m.seat === body.seat));
    if (!guest) throw changed();
    departed = guest.user_id;
    if (action === "remove") db.prepare("INSERT INTO lobby_removed(lobby_id,user_id) VALUES(?,?)").run(id, departed);
    db.prepare("DELETE FROM lobby_seats WHERE lobby_id=? AND user_id=?").run(id, departed);
  } else if (action === "bot") {
    const seat = whole(body.seat, "seat", 1);
    if (seat >= lobby.players || people(db, id).some(p => p.seat === seat)) throw changed();
    const bots = lineup(lobby);
    if (body.precon === null) delete bots[seat];
    else bots[seat] = botDeck(channel.tables, actor.user_id, lobby.server_id, body);
    db.prepare("UPDATE game_lobbies SET bots=? WHERE id=?").run(JSON.stringify(bots), id);
  } else if (action === "size") {
    const players = playerCount(body.players), members = people(db, id);
    if (players < members.length) throw new ServiceError("Choose enough seats for everyone at the table.");
    const bots = { ...lineup(lobby), ...addedBots(channel.tables, actor.user_id, lobby.server_id, body.bots, lobby.players, players) };
    for (let seat = players; seat < lobby.players; seat++) delete bots[seat];
    for (const guest of members.filter(m => m.seat >= players)) {
      let target = players - 1;
      while (members.some(m => m.seat === target)) target--;
      db.prepare("UPDATE lobby_seats SET seat=? WHERE lobby_id=? AND user_id=?").run(target, id, guest.user_id);
      guest.seat = target;
    }
    db.prepare("UPDATE game_lobbies SET players=?,bots=? WHERE id=?").run(players, JSON.stringify(bots), id);
  } else if (action === "deck") {
    const precon = whole(body.precon, "precon", 1);
    if (!channel.tables?.precon(precon)) throw new ServiceError("Choose a preconstructed deck.");
    db.prepare("UPDATE lobby_seats SET precon=? WHERE lobby_id=? AND user_id=?").run(precon, id, actor.user_id);
  } else if (action === "ready") {
    const { ready } = body;
    if (typeof ready !== "boolean") throw new ServiceError("ready must be true or false");
    const result = db.prepare(`UPDATE lobby_seats SET ready_for=? WHERE lobby_id=? AND user_id=? AND precon IS NOT NULL`)
      .run(ready ? lobby.revision : null, id, actor.user_id);
    if (!result.changes) throw new ServiceError("Choose a deck before marking yourself ready.");
  } else if (action === "link") {
    spendAction(db, actor, "link", now);
    db.prepare("UPDATE game_lobbies SET code=?, code_expires_at=? WHERE id=?").run(newLinkCode(), now + DAY, id);
  }
  db.prepare("UPDATE game_lobbies SET used_at=?, problem=NULL WHERE id=? AND state='open'").run(now, id);
  tell(db, id, channel.notify, departed);
  return leaving ? { ok: true } : { lobby: view(db, find(db, id)!, actor, channel) };
}

export function handleLobby(db: Database, name: keyof typeof LOBBY_ROUTES, actor: Actor | null,
  id: string | undefined, body: Body, channel: Channel) {
  return withTransaction(db, () => {
    const now = Date.now();
    if (name === "preview") return { preview: preview(db, actor, id!, now, channel) };
    requireActor(actor);
    requireUi(actor, "play with friends");
    if (name !== "read" && name !== "leave") requireWritable(db, actor);
    if (name === "join") return { lobby: view(db, join(db, actor, body, now, channel), actor, channel) };
    if (name === "create") return { lobby: view(db, recover(db, create(db, actor, body, now, channel.tables), now, channel.notify), actor, channel) };
    const who = caller(db, actor, id!);
    if (!who || !LOBBY_ROUTES[name].callers.includes(who)) throw gone();
    const row = find(db, id!);
    if (!row) throw gone();
    const lobby = recover(db, row, now, channel.notify);
    return name === "read" ? { lobby: view(db, lobby, actor, channel) } : update(db, actor, lobby, name, body, now, channel);
  });
}
