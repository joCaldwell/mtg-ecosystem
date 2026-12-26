import { searchName } from "./card-names.ts";
import { FRONT_TYPE } from "./deck/cover.ts";
import { DEFAULT_FORMAT, FORMATS } from "./formats.ts";
import type { Actor } from "./actor.ts";
import { Database } from "./sqlite.ts";
import { mkdirSync } from "node:fs";
import { gunzipSync, gzipSync } from "node:zlib";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { AppError } from "./errors.ts";
import { containsSlur, reservedHandle } from "./handles.ts";

export const PKG_ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
export const DATA_DIR = resolve(process.env.DECKBUILDER_DATA ?? join(PKG_ROOT, "data"));
export const DEFAULT_DB_PATH = resolve(process.env.DECKBUILDER_DB ?? join(DATA_DIR, "deck-builder.db"));

export const SCHEMA_VERSION = 44;

// Step 44, from 43: what each person keeps of a game, theirs alone. It outlives
// the game, whose id is therefore no foreign key, and goes with their account.
// `facts` is fixed at the start and `fate` is how their own part ended before
// the game did; `result` is null while the game runs. Of other people it holds
// no more than their recap shows (game/server/game-records.ts).
const GAME_RECORDS = `CREATE TABLE game_records (
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  game_id TEXT NOT NULL,
  seat INTEGER NOT NULL CHECK (seat BETWEEN 0 AND 5),
  title TEXT,
  facts TEXT NOT NULL CHECK (json_valid(facts)),
  fate TEXT CHECK (fate IN ('out','left')),
  done_at INTEGER,
  result TEXT CHECK (result IS NULL OR json_valid(result) AND done_at IS NOT NULL),
  PRIMARY KEY (user_id, game_id),
  UNIQUE (game_id, seat)
);
CREATE TABLE game_rounds (
  user_id INTEGER NOT NULL,
  game_id TEXT NOT NULL,
  round INTEGER NOT NULL,
  cursor TEXT NOT NULL,
  final INTEGER NOT NULL,
  seats TEXT NOT NULL CHECK(json_valid(seats)),
  PRIMARY KEY (user_id, game_id, round),
  FOREIGN KEY (user_id, game_id) REFERENCES game_records(user_id, game_id) ON DELETE CASCADE
);
CREATE TABLE game_replays (
  user_id INTEGER NOT NULL,
  game_id TEXT NOT NULL,
  schema_version INTEGER NOT NULL,
  rounds TEXT NOT NULL CHECK(json_valid(rounds)),
  partial INTEGER NOT NULL CHECK(partial IN (0, 1)),
  step_count INTEGER NOT NULL,
  last_cursor TEXT NOT NULL,
  choices_count INTEGER NOT NULL,
  byte_length INTEGER NOT NULL,
  payload BLOB NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (user_id, game_id),
  FOREIGN KEY (user_id, game_id) REFERENCES game_records(user_id, game_id) ON DELETE CASCADE
);
CREATE TRIGGER game_records_left AFTER UPDATE OF revoked_at ON game_people WHEN NEW.revoked_at IS NOT NULL
  BEGIN UPDATE game_records SET fate = coalesce(fate, 'left'), done_at = coalesce(done_at, NEW.revoked_at)
    WHERE game_id = NEW.game_id AND seat = NEW.seat AND result IS NULL; END;
CREATE TRIGGER game_records_orphaned BEFORE DELETE ON game_launches
  BEGIN UPDATE game_records SET done_at = coalesce(done_at, CAST(1000 * unixepoch('subsec') AS INTEGER)),
      result = '{"state":"interrupted","pause":"person_gone","outcome":null,"out":[],"bots":[]}'
    WHERE game_id = OLD.id AND result IS NULL; END;`;
interface OldDeck { deck_id?: number; revision?: number; precon?: number; name?: string; cards?: { oracle_id: string; role: string }[] }
/** Every saved game's people get their record; the owner's takes over the title, rounds and replay. */
function addGameRecords(db: Database) {
  const kept = ["game_rounds", "game_replays"] as const;
  const count = (table: string) => (db.prepare(`SELECT count(*) n FROM ${table}`).get() as { n: number }).n;
  for (const table of kept) db.exec(`ALTER TABLE ${table} RENAME TO old_${table}`);
  db.exec(GAME_RECORDS);
  const seated = db.prepare("SELECT seat, user_id, revoked_at FROM game_people WHERE game_id = ? ORDER BY seat");
  const put = db.prepare("INSERT INTO game_records(user_id, game_id, seat, title, facts, fate, done_at, result) VALUES (?,?,?,?,?,?,?,?)");
  for (const { id, user_id, title, record_json } of db.prepare("SELECT id, user_id, title, record_json FROM game_launches ORDER BY rowid").all() as { id: string; user_id: number; title: string | null; record_json: string }[]) {
    const game = JSON.parse(record_json) as { practice?: unknown; shared?: true; format: string; server?: string; lobby_id?: string; created_at: number; updated_at?: number; completed_at?: number;
      modes: string[]; deck?: OldDeck; others: OldDeck[] | null; identity: Record<string, string>; state?: string; pause?: string | null; outcome?: { kind: string } | null; out?: number[]; handed?: { seat: number; player: string }[] };
    if (game.practice) continue;
    const people = game.shared ? seated.all(id) as { seat: number; user_id: number | null; revoked_at: number | null }[] : [{ seat: 0, user_id, revoked_at: null }];
    const decks = game.others && [game.deck, ...game.others], over = game.state === "completed" || game.state === "interrupted";
    const out = game.out ?? [], bots = (game.handed ?? []).flatMap(({ seat, player }) => player === "bot" ? [seat] : []);
    const { profile, engine_build_id, server_build_id } = game.identity;
    for (const { seat: mine, user_id: person, revoked_at } of people) {
      if (person === null) continue;
      const host = person === user_id, own = decks ? decks[mine] : game.deck;
      const seats = game.modes.map((_mode, seat) => {
        const played = decks?.[seat], theirs = people.find(row => row.seat === seat);
        const commanders = (played?.cards ?? []).filter(card => card.role === "commander").map(card => card.oracle_id);
        const named = !!played && !commanders.length && (theirs ? seat === mine : host || played.precon !== undefined);
        return { ...(theirs && { person: theirs.user_id }), commanders,
          ...(named && (played.precon !== undefined ? { precon: played.precon, name: played.name } : { deck_id: played.deck_id })) };
      });
      const facts = { format: game.format, created_at: game.created_at, ...(game.shared && { shared: true }), ...(!decks && { board: true }), ...(game.lobby_id && { lobby_id: game.lobby_id }),
        ...(host && game.server && { server: game.server }), identity: { profile, engine_build_id, server_build_id },
        deck: own?.precon !== undefined ? { precon: own.precon, name: own.name, cards: own.cards } : { deck_id: own?.deck_id, revision: own?.revision, cards: own?.cards }, seats };
      const fate = out.includes(mine) && (game.shared || over) ? "out" : revoked_at !== null ? "left" : null;
      const done = revoked_at ?? (over ? game.completed_at ?? game.updated_at ?? 0 : fate ? game.updated_at ?? 0 : null);
      put.run(person, id, mine, host ? title : null, JSON.stringify(facts), fate, done,
        over ? JSON.stringify({ state: game.state, pause: game.pause ?? null, outcome: game.outcome ?? null, out, bots }) : null);
    }
  }
  for (const table of kept) {
    db.exec(`INSERT INTO ${table} SELECT g.user_id, o.* FROM old_${table} o JOIN game_launches g ON g.id = o.game_id JOIN game_records r ON r.game_id = g.id AND r.user_id = g.user_id ORDER BY o.rowid`);
    if (count(table) !== count(`old_${table}`)) throw new Error(`Step 44 lost a row of ${table}`);
    db.exec(`DROP TABLE old_${table}`);
  }
  db.exec("ALTER TABLE game_launches DROP COLUMN title");
}

// Step 43. A seat remembers only the chosen revision and consent key. The
// game owns the frozen list. No saved deck is held alive by a lobby.
const LOBBY_SEATS = `CREATE TABLE lobby_seats (
  lobby_id TEXT NOT NULL REFERENCES game_lobbies(id) ON DELETE CASCADE,
  seat INTEGER NOT NULL CHECK (seat BETWEEN 0 AND 5),
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  precon INTEGER,
  deck_id INTEGER,
  deck_revision INTEGER,
  ready_for INTEGER,
  lands_key TEXT,
  refused TEXT,
  CHECK ((deck_id IS NULL) = (deck_revision IS NULL)),
  CHECK (deck_id IS NULL OR precon IS NULL),
  PRIMARY KEY (lobby_id, seat),
  UNIQUE (lobby_id, user_id),
  CHECK (ready_for IS NULL OR precon IS NOT NULL OR deck_id IS NOT NULL)
) WITHOUT ROWID;
CREATE INDEX idx_lobby_seats_user ON lobby_seats(user_id);
CREATE TRIGGER lobby_seat_taken AFTER INSERT ON lobby_seats
  BEGIN UPDATE game_lobbies SET revision = revision + 1 WHERE id = NEW.lobby_id; END;
CREATE TRIGGER lobby_seat_left AFTER DELETE ON lobby_seats
  BEGIN UPDATE game_lobbies SET revision = revision + 1 WHERE id = OLD.lobby_id; END;
CREATE TRIGGER lobby_seat_changed AFTER UPDATE ON lobby_seats
  WHEN OLD.seat IS NOT NEW.seat OR OLD.user_id IS NOT NEW.user_id OR OLD.precon IS NOT NEW.precon
    OR OLD.deck_id IS NOT NEW.deck_id OR OLD.deck_revision IS NOT NEW.deck_revision
  BEGIN UPDATE game_lobbies SET revision = revision + 1 WHERE id = NEW.lobby_id; END;
CREATE TRIGGER lobby_seat_stays BEFORE UPDATE OF lobby_id ON lobby_seats WHEN OLD.lobby_id IS NOT NEW.lobby_id
  BEGIN SELECT RAISE(ABORT, 'Leave one lobby and join the other'); END;`;

const OWN_DECKS = `CREATE TEMP TABLE old_seats AS SELECT lobby_id,seat,user_id,precon FROM lobby_seats;
DROP TABLE lobby_seats;
${LOBBY_SEATS}
INSERT INTO lobby_seats(lobby_id,seat,user_id,precon) SELECT * FROM old_seats;
DROP TABLE old_seats;`;

// A bot belongs to the host's setup. A person occupying its seat takes
// precedence until they leave, including through a block, ban or deletion.
const LOBBY_BOTS = `ALTER TABLE game_lobbies ADD COLUMN bots TEXT NOT NULL DEFAULT '{}' CHECK (json_type(bots) = 'object');
CREATE TRIGGER lobby_bots_changed AFTER UPDATE OF bots ON game_lobbies WHEN OLD.bots <> NEW.bots
  BEGIN UPDATE game_lobbies SET revision = revision + 1 WHERE id = NEW.id; END;`;

// Step 38, from 37: playing together. A row of lobby_seats is a taken seat and
// a row of game_people a person's seat in a shared game. starting_revision is
// the revision a start froze and names that start; revision may rise under it. What a block, a ban
// or a deleted account does to either stands here and nowhere else.
/** A shared game that can still be played, as `g`. */
const UNFINISHED = "json_extract(g.record_json,'$.state') NOT IN ('completed','interrupted')";
const NOW_MS = "CAST(1000 * unixepoch('subsec') AS INTEGER)";
/** Of two people at one table the guest goes when the other is its host; of two guests, the one who blocked. */
const PARTED = (host: string) => `CASE ${host} WHEN NEW.user_id THEN NEW.blocked_id ELSE NEW.user_id END`;
const TOGETHER = `ALTER TABLE game_launches ADD COLUMN shared INTEGER GENERATED ALWAYS AS (coalesce(json_extract(record_json,'$.shared'),0)) VIRTUAL;
CREATE TRIGGER game_launches_stays_shared BEFORE UPDATE ON game_launches WHEN OLD.shared IS NOT NEW.shared
  BEGIN SELECT RAISE(ABORT, 'A game stays shared'); END;
CREATE TABLE game_lobbies (
  id TEXT PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  server_id TEXT NOT NULL REFERENCES game_servers(id) ON DELETE CASCADE,
  players INTEGER NOT NULL CHECK (players BETWEEN 2 AND 6),
  state TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open','starting','playing','closed')),
  code TEXT UNIQUE,
  code_expires_at INTEGER,
  revision INTEGER NOT NULL DEFAULT 0,
  starting_revision INTEGER,
  request_id TEXT NOT NULL,
  game_id TEXT REFERENCES game_launches(id) ON DELETE SET NULL,
  problem TEXT CHECK (problem IS NULL OR json_valid(problem)),
  used_at INTEGER NOT NULL,
  UNIQUE (user_id, request_id),
  CHECK (code IS NULL OR state = 'open'),
  CHECK ((starting_revision IS NULL) = (state <> 'starting')),
  CHECK ((code IS NULL) = (code_expires_at IS NULL))
);
${LOBBY_SEATS}
CREATE TABLE lobby_removed (
  lobby_id TEXT NOT NULL REFERENCES game_lobbies(id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  PRIMARY KEY (lobby_id, user_id)
) WITHOUT ROWID;
CREATE TABLE game_people (
  game_id TEXT NOT NULL REFERENCES game_launches(id) ON DELETE CASCADE,
  seat INTEGER NOT NULL CHECK (seat BETWEEN 0 AND 5),
  user_id INTEGER REFERENCES users(id) ON DELETE SET NULL,
  handle TEXT NOT NULL,
  revoked_at INTEGER,
  PRIMARY KEY (game_id, seat),
  UNIQUE (game_id, user_id)
) WITHOUT ROWID;
CREATE INDEX idx_game_people_user ON game_people(user_id);
CREATE VIEW game_grants AS
  SELECT id AS game_id, user_id, 0 AS seat, 1 AS owner FROM game_launches WHERE NOT shared
  UNION ALL SELECT p.game_id, p.user_id, p.seat, p.seat = 0 FROM game_people p JOIN game_launches g ON g.id = p.game_id AND g.shared
    WHERE p.user_id IS NOT NULL AND p.revoked_at IS NULL AND (p.seat = 0) = (p.user_id = g.user_id)
      AND json_extract(g.record_json, '$.modes[' || p.seat || ']') = 'person';
CREATE TRIGGER lobby_changed AFTER UPDATE ON game_lobbies
  WHEN OLD.server_id IS NOT NEW.server_id OR OLD.players IS NOT NEW.players OR OLD.state = 'starting' AND NEW.state = 'open'
  BEGIN UPDATE game_lobbies SET revision = revision + 1 WHERE id = NEW.id; END;
CREATE TRIGGER blocks_part_people AFTER INSERT ON blocks BEGIN
  DELETE FROM lobby_seats WHERE (lobby_id, user_id) IN (SELECT l.id, ${PARTED("l.user_id")} FROM game_lobbies l
    JOIN lobby_seats a ON a.lobby_id = l.id AND a.user_id = NEW.user_id JOIN lobby_seats b ON b.lobby_id = l.id AND b.user_id = NEW.blocked_id);
  UPDATE game_people SET revoked_at = ${NOW_MS} WHERE revoked_at IS NULL AND (game_id, user_id) IN (SELECT g.id, ${PARTED("g.user_id")} FROM game_launches g
    JOIN game_people a ON a.game_id = g.id AND a.user_id = NEW.user_id JOIN game_people b ON b.game_id = g.id AND b.user_id = NEW.blocked_id
    WHERE ${UNFINISHED});
END;
CREATE TRIGGER users_banned AFTER UPDATE OF standing ON users WHEN NEW.standing = 'banned' BEGIN
  DELETE FROM game_lobbies WHERE user_id = NEW.id;
  DELETE FROM lobby_seats WHERE user_id = NEW.id;
  UPDATE game_people SET revoked_at = ${NOW_MS} WHERE user_id = NEW.id AND revoked_at IS NULL
    AND game_id IN (SELECT g.id FROM game_launches g WHERE ${UNFINISHED});
END;
CREATE TRIGGER game_people_deleted AFTER UPDATE OF user_id ON game_people WHEN NEW.user_id IS NULL BEGIN
  UPDATE game_people SET handle = 'deleted_account', revoked_at = coalesce(revoked_at,
      (SELECT ${NOW_MS} FROM game_launches g WHERE g.id = NEW.game_id AND ${UNFINISHED}))
    WHERE game_id = NEW.game_id AND seat = NEW.seat;
END;`;
/** Step 38 for the saved games: one mode per seat, one wait per person. */
function seatModes(db: Database) {
  const set = db.prepare("UPDATE game_launches SET record_json = ? WHERE id = ?");
  for (const { id, record_json } of db.prepare("SELECT id, record_json FROM game_launches").all() as { id: string; record_json: string }[]) {
    const { bots, opponents, human_waiting_since: since, host_waiting_since: host, ...rest } = JSON.parse(record_json) as { bots?: unknown[] | null; opponents?: string[]; human_waiting_since?: number | null; host_waiting_since?: number | null };
    set.run(JSON.stringify({ ...rest, others: bots ?? null, modes: ["person", ...bots ? bots.map(() => "bot") : opponents ?? []],
      waits: since == null ? [] : [{ seat: 0, since, host_since: host ?? since }] }), id);
  }
}

// Step 37, from 36: a saved replay held every card of every deck in its match.
// It keeps only the cards its own steps name, which its player had seen. One
// that can't be read shows nothing and may hold those decks, so it goes.
function keepSeenReplayCards(db: Database) {
  const read = db.prepare("SELECT payload FROM game_replays WHERE game_id = ?"), drop = db.prepare("DELETE FROM game_replays WHERE game_id = ?");
  const set = db.prepare("UPDATE game_replays SET payload = ?, byte_length = ? WHERE game_id = ?");
  for (const { game_id } of db.prepare("SELECT game_id FROM game_replays").all() as { game_id: string }[]) {
    // Outside the catch: a failed read must not cost a good recording.
    const { payload } = read.get(game_id) as { payload: Uint8Array };
    let packed: Buffer;
    try {
      const { metadata, ...rest } = JSON.parse(gunzipSync(payload).toString("utf8")) as { metadata?: { cards?: OldCard[] } | null; read?: Record<string, unknown> };
      const seen = new Set<string>();
      delete rest.read?.catalog_sha256;
      namedCards(rest, seen);
      const cards = (metadata?.cards ?? []).filter(card => seen.has(card.oracle_id))
        .map(({ oracle_id, faces }) => ({ oracle_id, faces: faces.map(({ face_index: _, ...face }) => face) }));
      packed = gzipSync(JSON.stringify({ ...rest, cards }), { level: 6 });
    } catch { drop.run(game_id); continue; }
    set.run(packed, packed.length, game_id);
  }
}
/** The Oracle IDs in the fields that show a card, as the game server picks them. */
function namedCards(value: unknown, seen: Set<string>): void {
  if (value === null || typeof value !== "object") return;
  if (Array.isArray(value)) { for (const row of value) namedCards(row, seen); return; }
  for (const [key, field] of Object.entries(value)) {
    if (typeof field === "string") { if (key.endsWith("oracle_id") || key === "oracle" || key === "creator") seen.add(field); }
    else {
      if (key === "cards" && Array.isArray(field)) for (const id of field) if (typeof id === "string") seen.add(id);
      if ((key === "known_searched_hand" || key === "revealed_library_cards") && Array.isArray(field)) for (const row of field) if (typeof row?.[1] === "string") seen.add(row[1]);
      namedCards(field, seen);
    }
  }
}
interface OldCard { oracle_id: string; faces: { face_index: number }[] }

// Step 34, from 33: the cards an act put on the maybe list, so undo can take
// them off. They are outside the deck, so log_cards does not hold them.
const LOG_SHORTLISTED = "shortlisted TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(shortlisted))";

// Step 33, from 32: private viewer-only archived replay attachment for a
// finished game, separate from public round summaries.
const GAME_REPLAYS = `CREATE TABLE game_replays (
  game_id TEXT PRIMARY KEY REFERENCES game_launches(id) ON DELETE CASCADE,
  schema_version INTEGER NOT NULL,
  rounds TEXT NOT NULL CHECK(json_valid(rounds)),
  partial INTEGER NOT NULL CHECK(partial IN (0, 1)),
  step_count INTEGER NOT NULL,
  last_cursor TEXT NOT NULL,
  choices_count INTEGER NOT NULL,
  byte_length INTEGER NOT NULL,
  payload BLOB NOT NULL,
  updated_at INTEGER NOT NULL
);`;

// Step 31, from 30: query indexes for deck roster counts, pending inbox items,
// and public deck discovery.
const PERFORMANCE_INDEXES = `CREATE INDEX idx_proposals_deck_status ON proposals(deck_id, status);
CREATE INDEX idx_proposal_items_proposal_status ON proposal_items(proposal_id, status);
CREATE INDEX idx_document_edits_deck_status ON document_edits(deck_id, status);
CREATE INDEX idx_decks_public_visibility ON decks(visibility, slug) WHERE visibility = 'public' AND slug IS NOT NULL;`;

const GAME_HISTORY = `ALTER TABLE game_launches ADD COLUMN title TEXT;
CREATE TABLE game_rounds (
  game_id TEXT NOT NULL REFERENCES game_launches(id) ON DELETE CASCADE,
  round INTEGER NOT NULL,
  cursor TEXT NOT NULL,
  final INTEGER NOT NULL,
  seats TEXT NOT NULL CHECK(json_valid(seats)),
  PRIMARY KEY(game_id, round)
);`;

// Step 29, from 28: the board a game was launched from, kept only until its
// server holds the match.
const GAME_BOARDS = `CREATE TABLE game_boards (
  game_id TEXT PRIMARY KEY REFERENCES game_launches(id) ON DELETE CASCADE,
  board_json TEXT NOT NULL CHECK(json_valid(board_json))
);`;

// Step 42, from 41: a match of several games, open until `closed_reason` says
// why not. `registered` is every seat's deck and sideboard as admitted; the
// score is only ever counted from its games. One account has one open match.
const GAME_MATCHES = `CREATE TABLE game_matches (
  id TEXT PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  request_id TEXT NOT NULL,
  input_hash TEXT NOT NULL,
  format TEXT NOT NULL,
  length INTEGER NOT NULL,
  server TEXT,
  registered TEXT NOT NULL CHECK(json_valid(registered)),
  first_chooser INTEGER NOT NULL,
  title TEXT,
  created_at INTEGER NOT NULL,
  closed_reason TEXT,
  UNIQUE(user_id, request_id)
);
CREATE UNIQUE INDEX idx_game_matches_open ON game_matches(user_id) WHERE closed_reason IS NULL;
CREATE TRIGGER game_matches_immutable BEFORE UPDATE ON game_matches
      WHEN OLD.id IS NOT NEW.id OR OLD.user_id IS NOT NEW.user_id
        OR OLD.request_id IS NOT NEW.request_id OR OLD.input_hash IS NOT NEW.input_hash
        OR OLD.format IS NOT NEW.format OR OLD.length IS NOT NEW.length OR OLD.server IS NOT NEW.server
        OR OLD.registered IS NOT NEW.registered OR OLD.first_chooser IS NOT NEW.first_chooser
        OR OLD.closed_reason IS NOT NULL AND OLD.closed_reason IS NOT NEW.closed_reason
      BEGIN SELECT RAISE(ABORT, 'A match is immutable'); END;
ALTER TABLE game_launches ADD COLUMN match_id TEXT REFERENCES game_matches(id) ON DELETE CASCADE;
ALTER TABLE game_launches ADD COLUMN match_number INTEGER CHECK ((match_id IS NULL) = (match_number IS NULL));
CREATE UNIQUE INDEX idx_game_launches_match ON game_launches(match_id, match_number);
DROP TRIGGER IF EXISTS game_launches_immutable;
CREATE TRIGGER game_launches_immutable BEFORE UPDATE ON game_launches
      WHEN OLD.id IS NOT NEW.id OR OLD.user_id IS NOT NEW.user_id
        OR OLD.request_id IS NOT NEW.request_id OR OLD.input_hash IS NOT NEW.input_hash
        OR OLD.match_id IS NOT NEW.match_id OR OLD.match_number IS NOT NEW.match_number
        OR json_extract(OLD.record_json,'$.deck') IS NOT json_extract(NEW.record_json,'$.deck')
        OR json_extract(OLD.record_json,'$.identity') IS NOT json_extract(NEW.record_json,'$.identity')
        OR json_extract(OLD.record_json,'$.server') IS NOT json_extract(NEW.record_json,'$.server')
        OR json_extract(OLD.record_json,'$.starting_player') IS NOT json_extract(NEW.record_json,'$.starting_player')
      BEGIN SELECT RAISE(ABORT, 'Game capture is immutable'); END;`;

// A deleted game leaves the job that has its host delete it too. Only the
// owner's removal of a reported game takes the job back (games.ts).
const STOP_HANDOFF = `CREATE TRIGGER game_launches_stop_handoff BEFORE DELETE ON game_launches
      BEGIN INSERT INTO game_stop_jobs(id,target_json)
        VALUES(OLD.id,json_patch(json_object('id',OLD.id,'identity',json_extract(OLD.record_json,'$.identity')),
          CASE WHEN json_type(OLD.record_json,'$.server') = 'text'
            THEN json_object('server',json_extract(OLD.record_json,'$.server')) ELSE '{}' END))
        ON CONFLICT(id) DO NOTHING;
      END;`;

// Step 30, from 29: "Report a problem". A row begins when the owner opens the
// form, which fixes `answer`, and is a report once sent. It outlives the game's
// own row, so it names no foreign key there and keeps its own stop target (id,
// build, server). A report goes only with its account, and the game with it.
const GAME_REPORTS = `CREATE TABLE game_reports (
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  request_id TEXT NOT NULL,
  game_id TEXT NOT NULL,
  target_json TEXT NOT NULL CHECK(json_valid(target_json)),
  answer INTEGER NOT NULL,
  note TEXT,
  opened_at INTEGER NOT NULL,
  sent_at INTEGER,
  PRIMARY KEY(user_id, request_id)
);
CREATE INDEX idx_game_reports_game ON game_reports(game_id);
CREATE TRIGGER game_reports_stop_handoff BEFORE DELETE ON game_reports
      WHEN OLD.sent_at IS NOT NULL
      BEGIN INSERT INTO game_stop_jobs(id,target_json) VALUES(OLD.game_id,OLD.target_json)
        ON CONFLICT(id) DO NOTHING;
      END;`;

// Discovery (contract §18.6, §19.7). A view row names no one: the viewer is
// an HMAC under a salt held only in memory for one UTC day. Rows past the
// most-viewed window are pruned when the salt rotates. public_since is when
// the deck last became Public, for Newest.
const DISCOVERY = `CREATE TABLE deck_views (
  deck_id INTEGER NOT NULL REFERENCES decks(id) ON DELETE CASCADE,
  day TEXT NOT NULL,
  viewer TEXT NOT NULL,
  PRIMARY KEY (deck_id, day, viewer)
) WITHOUT ROWID;
CREATE INDEX idx_deck_views_day ON deck_views(day);
CREATE TABLE public_since (
  deck_id INTEGER PRIMARY KEY REFERENCES decks(id) ON DELETE CASCADE,
  at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_decks_parent_slug ON decks(parent_slug) WHERE parent_slug IS NOT NULL;`;

// Community safety (contract §19). Blocks are one-way. A report names a
// moderation target: its kind is checked in safety.ts, not here, so later
// kinds need no table rebuild; ref is the target's own id and user_id whose
// content it is. A report with no user_id is the name filter's flag. The log
// and the banned sign-in digests outlive the accounts they name.
const SAFETY = `CREATE TABLE blocks (
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  blocked_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  PRIMARY KEY (user_id, blocked_id)
) WITHOUT ROWID;
CREATE INDEX idx_blocks_blocked ON blocks(blocked_id);
CREATE TABLE moderation_targets (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  kind TEXT NOT NULL,
  ref INTEGER NOT NULL,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  hidden_at TEXT,
  UNIQUE (kind, ref)
);
CREATE INDEX idx_moderation_targets_user ON moderation_targets(user_id);
CREATE TABLE reports (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  target_id INTEGER NOT NULL REFERENCES moderation_targets(id) ON DELETE CASCADE,
  user_id INTEGER REFERENCES users(id) ON DELETE CASCADE,
  reason TEXT NOT NULL,
  note TEXT NOT NULL DEFAULT '',
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  resolved_at TEXT,
  UNIQUE (target_id, user_id)
);
CREATE INDEX idx_reports_user ON reports(user_id);
CREATE TABLE moderation_log (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  actor_user_id INTEGER NOT NULL,
  action TEXT NOT NULL,
  target_kind TEXT NOT NULL,
  target_ref INTEGER NOT NULL,
  target_user_id INTEGER NOT NULL,
  reason TEXT NOT NULL,
  at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE banned_identities (
  key_hash TEXT PRIMARY KEY,
  banned_at TEXT NOT NULL DEFAULT (datetime('now'))
) WITHOUT ROWID;`;

// Playgroups (contract §18.8, §19). The owner is user_id. A link's code is
// its bearer secret, stored plain so its creator can show it again; uses
// counts joins through it. group_since is when a deck last became readable
// by its owner's playgroups (Playgroups or Public), for the feed's shares.
const PLAYGROUPS = `CREATE TABLE playgroups (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  banner_oracle_id TEXT,
  links_off INTEGER NOT NULL DEFAULT 0 CHECK (links_off IN (0, 1)),
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_playgroups_user ON playgroups(user_id);
CREATE TABLE playgroup_members (
  playgroup_id INTEGER NOT NULL REFERENCES playgroups(id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  joined_at TEXT NOT NULL DEFAULT (datetime('now')),
  PRIMARY KEY (playgroup_id, user_id)
) WITHOUT ROWID;
CREATE INDEX idx_playgroup_members_user ON playgroup_members(user_id);
CREATE TABLE playgroup_removed (
  playgroup_id INTEGER NOT NULL REFERENCES playgroups(id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  PRIMARY KEY (playgroup_id, user_id)
) WITHOUT ROWID;
CREATE TABLE playgroup_links (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  playgroup_id INTEGER NOT NULL REFERENCES playgroups(id) ON DELETE CASCADE,
  code TEXT NOT NULL UNIQUE,
  created_by INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  expires_at TEXT NOT NULL,
  max_uses INTEGER NOT NULL CHECK (max_uses > 0),
  uses INTEGER NOT NULL DEFAULT 0,
  revoked_at TEXT
);
CREATE INDEX idx_playgroup_links_group ON playgroup_links(playgroup_id);
CREATE TABLE playgroup_invites (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  playgroup_id INTEGER NOT NULL REFERENCES playgroups(id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  invited_by INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at TEXT NOT NULL DEFAULT (datetime('now')),
  UNIQUE (playgroup_id, user_id)
);
CREATE INDEX idx_playgroup_invites_user ON playgroup_invites(user_id);
CREATE TABLE playgroup_posts (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  playgroup_id INTEGER NOT NULL REFERENCES playgroups(id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  body TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_playgroup_posts_group ON playgroup_posts(playgroup_id, id);
CREATE INDEX idx_playgroup_posts_user ON playgroup_posts(user_id);
CREATE TABLE playgroup_mentions (
  post_id INTEGER NOT NULL REFERENCES playgroup_posts(id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  seen_at TEXT,
  PRIMARY KEY (post_id, user_id)
) WITHOUT ROWID;
CREATE INDEX idx_playgroup_mentions_user ON playgroup_mentions(user_id);
CREATE TABLE group_since (
  deck_id INTEGER PRIMARY KEY REFERENCES decks(id) ON DELETE CASCADE,
  at TEXT NOT NULL DEFAULT (datetime('now'))
);`;

// Deck comments (contract §19.3). A comment by a deleted account that others
// replied to keeps its row as user 0 with an empty body (§19.8). A notice is
// an Inbox line: the deck's owner (mention 0) or someone it mentions
// (mention 1). A deck in comments_off takes no comments and shows none.
const COMMENTS = `CREATE TABLE deck_comments (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  deck_id INTEGER NOT NULL REFERENCES decks(id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users(id),
  body TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX idx_deck_comments_deck ON deck_comments(deck_id, id);
CREATE INDEX idx_deck_comments_user ON deck_comments(user_id);
CREATE TABLE comment_notices (
  comment_id INTEGER NOT NULL REFERENCES deck_comments(id) ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  mention INTEGER NOT NULL CHECK (mention IN (0, 1)),
  seen_at TEXT,
  PRIMARY KEY (comment_id, user_id)
) WITHOUT ROWID;
CREATE INDEX idx_comment_notices_user ON comment_notices(user_id);
CREATE TABLE comments_off (
  deck_id INTEGER PRIMARY KEY REFERENCES decks(id) ON DELETE CASCADE
);`;

// The current shape, run once on a new file. SQLite stores each CREATE
// statement's text, comments inside it included, in sqlite_master, and an
// existing file keeps the text it was made with: change a statement only
// together with a step that brings existing files to the same text.
// One row per card with a count in the deck and one in the sideboard, each with
// its own chosen printings. SQLite quotes a renamed table's name in the stored
// text, so a new file's is quoted too.
const deckCards = (name: string) => `CREATE TABLE ${name} (
  deck_id   INTEGER NOT NULL REFERENCES decks(id) ON DELETE CASCADE,
  oracle_id TEXT NOT NULL REFERENCES cards(oracle_id),
  slot_id   INTEGER REFERENCES slots(id) ON DELETE SET NULL,
  role      TEXT NOT NULL DEFAULT 'card' CHECK (role IN ('card', 'commander', 'companion')),
  -- The maybe list (spec §5.4): considered for the deck but in neither pile.
  -- A flag rather than a role or a slot because it is orthogonal to both — a
  -- parked card keeps the slot it would fill and the tags describing it.
  maybe     INTEGER NOT NULL DEFAULT 0,
  -- Why a card was shortlisted. Free text, linted on write (spec §10.5).
  maybe_note TEXT NOT NULL DEFAULT '',
  quantity  INTEGER NOT NULL DEFAULT 1 CHECK (quantity >= 0),
  side      INTEGER NOT NULL DEFAULT 0 CHECK (side >= 0),
  added_at  TEXT NOT NULL DEFAULT (datetime('now')),
  printings TEXT NOT NULL DEFAULT '[]',
  side_printings TEXT NOT NULL DEFAULT '[]',
  CHECK (quantity + side > 0),
  CHECK (maybe = 0 OR side = 0),
  PRIMARY KEY (deck_id, oracle_id)
);`;

const PROPOSAL_ITEMS = `CREATE TABLE proposal_items (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  proposal_id INTEGER NOT NULL REFERENCES proposals(id) ON DELETE CASCADE,
  action      TEXT NOT NULL CHECK (action IN ('add', 'cut', 'printing')),
  oracle_id   TEXT NOT NULL REFERENCES cards(oracle_id),
  slot_id     INTEGER,
  secondary_slot_ids_json TEXT,
  -- Spec §8.1: an accepted cut moves the card to the maybe list instead of
  -- out of the deck. Only ever set on a cut.
  to_maybe    INTEGER NOT NULL DEFAULT 0 CHECK (to_maybe IN (0, 1)),
  reason      TEXT NOT NULL,
  group_id    TEXT,
  status      TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'accepted', 'rejected')),
  resolved_at TEXT,
  printings TEXT
);`;

// The pile an act changed: 1 is the sideboard.
const SIDE = "side INTEGER NOT NULL DEFAULT 0 CHECK (side IN (0, 1))";

const LOG_CARDS = `CREATE TABLE log_cards (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  log_id     INTEGER NOT NULL REFERENCES log(id) ON DELETE CASCADE,
  deck_id    INTEGER NOT NULL,
  oracle_id  TEXT NOT NULL,
  card_name  TEXT NOT NULL,
  -- The change in question. For a rejection it is what was proposed and not
  -- done; for every other kind it is what was applied.
  action     TEXT NOT NULL CHECK (action IN ('add', 'cut', 'printing', 'role')),
  quantity   INTEGER NOT NULL DEFAULT 1,
  item_id    INTEGER,
  -- The proposer's reason for this item, kept beside the ruling.
  reason     TEXT NOT NULL DEFAULT '',
  -- Undo payload: for a cut, how the row looked before; for a role change,
  -- the role it had.
  before_json TEXT
);`;

// The formats around an act that changed a deck's, so undo can restore it.
const LOG_FORMAT = "format_json TEXT CHECK (json_valid(format_json))";
const DECK_FORMAT = "format TEXT NOT NULL DEFAULT 'commander'";
const DECK_COVER = "cover_oracle_id TEXT REFERENCES cards(oracle_id)";
const CARD_LEGALITIES = "legalities TEXT NOT NULL DEFAULT '{}'";
const CARD_RARITY = "rarity TEXT";
const EDIT_VERSION_DECKS = `CREATE TRIGGER edit_version_decks AFTER UPDATE OF name,category,parent_id,visibility,publish_decisions,format,cover_oracle_id ON decks
      BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.id; END;`;
const SCHEMA = `
-- Explicit physical evidence survives deck membership, forks and deletion.
-- NULL quantities mean unknown, never a count derived from deck appearances.
CREATE TABLE ownership_evidence (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  oracle_id TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('owned', 'unowned', 'unknown')),
  quantity INTEGER CHECK (quantity >= 0),
  available_quantity INTEGER CHECK (available_quantity >= 0),
  basis TEXT NOT NULL,
  author TEXT NOT NULL,
  source_deck_id INTEGER,
  source_deck_name TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
, user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id), author_user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id), author_via TEXT NOT NULL DEFAULT 'ui' CHECK (author_via IN ('ui','agent')), author_label TEXT NOT NULL DEFAULT 'ui');

CREATE TABLE cards (
  oracle_id        TEXT PRIMARY KEY,
  name             TEXT NOT NULL,
  mana_cost        TEXT,
  cmc              REAL NOT NULL,
  type_line        TEXT NOT NULL,
  oracle_text      TEXT NOT NULL,
  power            TEXT,
  toughness        TEXT,
  loyalty          TEXT,
  power_num        REAL,
  toughness_num    REAL,
  loyalty_num      REAL,
  colors           TEXT NOT NULL,
  color_identity   TEXT NOT NULL,
  colors_mask      INTEGER NOT NULL,
  ci_mask          INTEGER NOT NULL,
  colors_count     INTEGER NOT NULL,
  ci_count         INTEGER NOT NULL,
  is_commander     INTEGER NOT NULL,
  game_changer     INTEGER CHECK (game_changer IN (0, 1)),
  layout           TEXT NOT NULL,
  faces_json       TEXT,
  image_small      TEXT,
  image_normal     TEXT,
  image_art_crop   TEXT,
  retired          INTEGER NOT NULL DEFAULT 0 CHECK (retired IN (0, 1)),
  -- oracle text minus reminder text, faces joined; what o: searches
  search_text      TEXT NOT NULL,
  -- oracle text including reminder text; what fo: searches
  full_search_text TEXT NOT NULL
, artist TEXT, search_name TEXT NOT NULL DEFAULT '', ${CARD_LEGALITIES}, ${CARD_RARITY});

-- Exact-resolution table (contract §4.3): full name plus each face name,
-- normalized. Never used for fuzzy matching.
CREATE TABLE card_names (
  name_norm TEXT NOT NULL,
  oracle_id TEXT NOT NULL REFERENCES cards(oracle_id) ON DELETE CASCADE,
  PRIMARY KEY (name_norm, oracle_id)
);

CREATE VIRTUAL TABLE cards_fts USING fts5(
  name, search_text, oracle_id UNINDEXED
);

CREATE TABLE meta (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE slots (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  deck_id    INTEGER NOT NULL REFERENCES decks(id) ON DELETE CASCADE,
  name       TEXT NOT NULL,
  target_min INTEGER,
  target_max INTEGER,
  position   INTEGER NOT NULL DEFAULT 0,
  UNIQUE (deck_id, name COLLATE NOCASE)
);

CREATE TABLE tags (
  id      INTEGER PRIMARY KEY AUTOINCREMENT,
  deck_id INTEGER NOT NULL REFERENCES decks(id) ON DELETE CASCADE,
  name    TEXT NOT NULL,
  UNIQUE (deck_id, name COLLATE NOCASE)
);

${deckCards('"deck_cards"')}

-- slot_id is the primary purpose; additional purposes belong to the same
-- deck and survive parking, forks and membership undo (contract §5).
CREATE TABLE deck_card_secondary_slots (
  deck_id INTEGER NOT NULL,
  oracle_id TEXT NOT NULL,
  slot_id INTEGER NOT NULL,
  PRIMARY KEY (deck_id, oracle_id, slot_id),
  FOREIGN KEY (deck_id, slot_id) REFERENCES slots(deck_id, id) ON DELETE CASCADE,
  FOREIGN KEY (deck_id, oracle_id) REFERENCES deck_cards(deck_id, oracle_id) ON DELETE CASCADE
);

CREATE TABLE deck_card_tags (
  deck_id   INTEGER NOT NULL,
  oracle_id TEXT NOT NULL,
  tag_id    INTEGER NOT NULL,
  PRIMARY KEY (deck_id, oracle_id, tag_id),
  FOREIGN KEY (deck_id, tag_id) REFERENCES tags(deck_id, id) ON DELETE CASCADE,
  FOREIGN KEY (deck_id, oracle_id) REFERENCES deck_cards(deck_id, oracle_id) ON DELETE CASCADE
);

-- The brief (contract §6): thesis and constraints freeform, engines structured.
CREATE TABLE briefs (
  deck_id        INTEGER PRIMARY KEY REFERENCES decks(id) ON DELETE CASCADE,
  thesis         TEXT NOT NULL DEFAULT '',
  constraints_md TEXT NOT NULL DEFAULT '',
  updated_at     TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE engines (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  deck_id     INTEGER NOT NULL REFERENCES decks(id) ON DELETE CASCADE,
  name        TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  UNIQUE (deck_id, name COLLATE NOCASE)
);

-- Pieces are card references so "is every piece present" is a check (§9).
CREATE TABLE engine_pieces (
  engine_id INTEGER NOT NULL REFERENCES engines(id) ON DELETE CASCADE,
  oracle_id TEXT NOT NULL REFERENCES cards(oracle_id),
  note      TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (engine_id, oracle_id)
);

-- Agent-proposed edits to either document (contract §6). deck_id is NULL for the
-- profile. The owner sees a diff and rules on it.
CREATE TABLE document_edits (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  deck_id      INTEGER REFERENCES decks(id) ON DELETE CASCADE,
  kind         TEXT NOT NULL CHECK (kind IN ('profile', 'thesis', 'constraints', 'engine_set', 'engine_remove', 'power_target')),
  payload_json TEXT NOT NULL,
  reason       TEXT NOT NULL,
  author       TEXT NOT NULL,
  status       TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'accepted', 'rejected')),
  created_at   TEXT NOT NULL DEFAULT (datetime('now')),
  resolved_at  TEXT
, base_revision INTEGER, disposition TEXT NOT NULL DEFAULT 'current', superseded_by INTEGER, group_id INTEGER, user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id), author_user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id), author_via TEXT NOT NULL DEFAULT 'ui' CHECK (author_via IN ('ui','agent')), author_label TEXT NOT NULL DEFAULT 'ui', author_token_id INTEGER REFERENCES agent_tokens(id), author_oauth_client_id TEXT);

-- Spec §5.7: the target is an owner's document; assessments retain attribution
-- and the exact deck revision. Neither changes deck membership or revision.
CREATE TABLE power_targets (
  deck_id INTEGER PRIMARY KEY REFERENCES decks(id) ON DELETE CASCADE,
  target_json TEXT NOT NULL,
  author TEXT NOT NULL,
  updated_at TEXT NOT NULL DEFAULT (datetime('now'))
, author_user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id), author_via TEXT NOT NULL DEFAULT 'ui' CHECK (author_via IN ('ui','agent')), author_label TEXT NOT NULL DEFAULT 'ui');

CREATE TABLE power_assessments (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  deck_id INTEGER NOT NULL REFERENCES decks(id) ON DELETE CASCADE,
  profile_json TEXT NOT NULL,
  game_changers_json TEXT NOT NULL,
  revision INTEGER NOT NULL,
  evidence TEXT NOT NULL CHECK (evidence IN ('list', 'goldfish', 'games')),
  confidence TEXT NOT NULL CHECK (confidence IN ('tentative', 'supported')),
  notes TEXT NOT NULL,
  author TEXT NOT NULL,
  owner_touched INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
, author_user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id), author_via TEXT NOT NULL DEFAULT 'ui' CHECK (author_via IN ('ui','agent')), author_label TEXT NOT NULL DEFAULT 'ui');

CREATE TABLE proposals (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  deck_id    INTEGER NOT NULL REFERENCES decks(id) ON DELETE CASCADE,
  summary    TEXT NOT NULL DEFAULT '',
  author     TEXT NOT NULL,
  status     TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'resolved')),
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
, base_revision INTEGER, disposition TEXT NOT NULL DEFAULT 'current', superseded_by INTEGER, author_user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id), author_via TEXT NOT NULL DEFAULT 'ui' CHECK (author_via IN ('ui','agent')), author_label TEXT NOT NULL DEFAULT 'ui', author_token_id INTEGER REFERENCES agent_tokens(id), author_oauth_client_id TEXT);

${PROPOSAL_ITEMS}

-- The rulings log (contract §8) is the version history. One row per act: a
-- ruling on one or more proposal items, a direct edit, an import, an undo.
-- The cards an act touched are in log_cards, so "what has been decided about
-- this card in this deck" (§8) is one indexed query whatever the act was.
CREATE TABLE log (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  -- NULL only for rulings on profile edits, which belong to no deck.
  deck_id       INTEGER REFERENCES decks(id) ON DELETE CASCADE,
  -- Deck revision after the act (unchanged by rejections).
  revision      INTEGER NOT NULL DEFAULT 0,
  kind          TEXT NOT NULL CHECK (kind IN ('accept', 'reject', 'edit', 'import', 'undo')),
  -- What the act was, in one line. For rulings on document edits this names
  -- the edit; for imports and batch edits it summarizes the change.
  summary       TEXT NOT NULL DEFAULT '',
  -- The owner's optional free-text reason for a ruling (spec §8.2).
  ruling_reason TEXT NOT NULL DEFAULT '',
  proposal_id   INTEGER,
  document_edit_id INTEGER,
  author        TEXT NOT NULL,
  undo_of       INTEGER REFERENCES log(id),
  undone_by     INTEGER REFERENCES log(id),
  -- Spec §8.4: unset until an agent has read this entry.
  reviewed_at   TEXT,
  ts            TEXT NOT NULL DEFAULT (datetime('now'))
, user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id), author_user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id), author_via TEXT NOT NULL DEFAULT 'ui' CHECK (author_via IN ('ui','agent')), author_label TEXT NOT NULL DEFAULT 'ui', hidden INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0, 1)), ${LOG_SHORTLISTED}, ${LOG_FORMAT});

${LOG_CARDS}

-- Memories (contract §7). Rows, not files, so the app can attach one to a card
-- or a deck and surface it without the agent going looking.
CREATE TABLE memories (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  text          TEXT NOT NULL,
  scope         TEXT NOT NULL CHECK (scope IN ('global', 'deck')),
  deck_id       INTEGER REFERENCES decks(id) ON DELETE CASCADE,
  basis         TEXT NOT NULL CHECK (basis IN ('stated', 'inferred')),
  author        TEXT NOT NULL,
  -- Set once the owner has written or edited this memory. An agent cannot
  -- edit, supersede or retire it after that (spec §7.3).
  owner_touched INTEGER NOT NULL DEFAULT 0,
  source_log_id INTEGER,
  deck_revision INTEGER,
  status        TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'superseded', 'retired')),
  superseded_by INTEGER REFERENCES memories(id),
  created_at    TEXT NOT NULL DEFAULT (datetime('now')),
  revised_at    TEXT NOT NULL DEFAULT (datetime('now')), user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id), author_user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id), author_via TEXT NOT NULL DEFAULT 'ui' CHECK (author_via IN ('ui','agent')), author_label TEXT NOT NULL DEFAULT 'ui',
  CHECK ((scope = 'deck') = (deck_id IS NOT NULL))
);

CREATE TABLE memory_cards (
  memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
  oracle_id TEXT NOT NULL REFERENCES cards(oracle_id),
  PRIMARY KEY (memory_id, oracle_id)
);

CREATE VIRTUAL TABLE memories_fts USING fts5(
  text, memory_id UNINDEXED
);

CREATE TABLE playtest_observations (
  deck_id INTEGER NOT NULL REFERENCES decks(id) ON DELETE CASCADE,
  request_id TEXT NOT NULL,
  memory_id INTEGER NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
  input_json TEXT NOT NULL,
  PRIMARY KEY(deck_id, request_id)
);

-- Every agent write, approved or not (contract §11): the audit trail for writes
-- that needed no approval.
CREATE TABLE activity (
  id      INTEGER PRIMARY KEY AUTOINCREMENT,
  ts      TEXT NOT NULL DEFAULT (datetime('now')),
  actor   TEXT NOT NULL,
  action  TEXT NOT NULL,
  deck_id INTEGER,
  summary TEXT NOT NULL
, user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id), actor_user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id), actor_via TEXT NOT NULL DEFAULT 'agent' CHECK (actor_via IN ('ui','agent')), actor_label TEXT NOT NULL DEFAULT 'agent');

CREATE TABLE users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    handle TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(handle) BETWEEN 3 AND 24 AND handle NOT GLOB '*[^a-z0-9_-]*'),
    display_name TEXT NOT NULL, auth_id TEXT UNIQUE,
    is_admin INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now')), deleted_at TEXT
  , needs_handle INTEGER NOT NULL DEFAULT 0, standing TEXT NOT NULL DEFAULT 'active' CHECK (standing IN ('active','suspended','banned')), age_confirmed_at TEXT, banner_oracle_id TEXT, banner_printing_id TEXT, banner_art_crop TEXT, banner_artist TEXT, name_chosen INTEGER NOT NULL DEFAULT 0, avatar_oracle_id TEXT, avatar_printing_id TEXT, avatar_art_crop TEXT, avatar_artist TEXT);

-- The player profile (contract §6): one row, the owner's document.
CREATE TABLE "profile" (
      user_id INTEGER PRIMARY KEY REFERENCES users(id), body_md TEXT NOT NULL DEFAULT '',
      updated_at TEXT NOT NULL DEFAULT (datetime('now'))
    );

-- One resumable solo table per deck; no completed-game archive.
CREATE TABLE "playtest_sessions" (
      deck_id INTEGER NOT NULL REFERENCES decks(id) ON DELETE CASCADE,
      user_id INTEGER NOT NULL REFERENCES users(id), payload_json TEXT NOT NULL,
      PRIMARY KEY(deck_id, user_id)
    );

CREATE TABLE user_settings (
      user_id INTEGER NOT NULL REFERENCES users(id), key TEXT NOT NULL, value TEXT NOT NULL,
      PRIMARY KEY(user_id, key)
    );

CREATE TABLE agent_tokens (
      id INTEGER PRIMARY KEY AUTOINCREMENT, user_id INTEGER NOT NULL REFERENCES users(id),
      label TEXT NOT NULL, prefix TEXT NOT NULL, token_hash TEXT NOT NULL UNIQUE,
      created_at TEXT NOT NULL DEFAULT (datetime('now')), last_used_at TEXT, revoked_at TEXT
    );

CREATE TABLE "user" ("id" text not null primary key, "name" text not null, "email" text not null unique, "emailVerified" integer not null, "image" text, "createdAt" date not null, "updatedAt" date not null, "signupHandle" text);

CREATE TABLE "session" ("id" text not null primary key, "expiresAt" date not null, "token" text not null unique, "createdAt" date not null, "updatedAt" date not null, "ipAddress" text, "userAgent" text, "userId" text not null references "user" ("id") on delete cascade);

CREATE TABLE "account" ("id" text not null primary key, "accountId" text not null, "providerId" text not null, "userId" text not null references "user" ("id") on delete cascade, "accessToken" text, "refreshToken" text, "idToken" text, "accessTokenExpiresAt" date, "refreshTokenExpiresAt" date, "scope" text, "password" text, "createdAt" date not null, "updatedAt" date not null);

CREATE TABLE "verification" ("id" text not null primary key, "identifier" text not null, "value" text not null, "expiresAt" date not null, "createdAt" date not null, "updatedAt" date not null);

CREATE TABLE "jwks" ("id" text not null primary key, "publicKey" text not null, "privateKey" text not null, "createdAt" date not null, "expiresAt" date, "alg" text, "crv" text);

CREATE TABLE "oauthClient" ("id" text not null primary key, "clientId" text not null unique, "clientSecret" text, "clientDiscoveryId" text, "disabled" integer, "skipConsent" integer, "enableEndSession" integer, "subjectType" text, "scopes" text, "clientCredentialsScopes" text, "userId" text references "user" ("id") on delete cascade, "createdAt" date, "updatedAt" date, "name" text, "uri" text, "icon" text, "contacts" text, "tos" text, "policy" text, "softwareId" text, "softwareVersion" text, "softwareStatement" text, "redirectUris" text not null, "postLogoutRedirectUris" text, "backchannelLogoutUri" text, "backchannelLogoutSessionRequired" integer, "tokenEndpointAuthMethod" text, "applicationType" text, "jwks" text, "jwksUri" text, "grantTypes" text, "responseTypes" text, "requirePKCE" integer, "dpopBoundAccessTokens" integer, "referenceId" text, "metadata" text);

CREATE TABLE "oauthResource" ("id" text not null primary key, "identifier" text not null unique, "name" text not null, "accessTokenTtl" integer, "refreshTokenTtl" integer, "signingAlgorithm" text, "signingKeyId" text, "allowedScopes" text, "customClaims" text, "dpopBoundAccessTokensRequired" integer, "disabled" integer, "createdAt" date, "updatedAt" date, "policyVersion" integer, "metadata" text);

CREATE TABLE "oauthClientResource" ("id" text not null primary key, "clientId" text not null references "oauthClient" ("clientId") on delete cascade, "resourceId" text not null references "oauthResource" ("identifier") on delete cascade, "metadata" text, "createdAt" date);

CREATE TABLE "oauthRefreshToken" ("id" text not null primary key, "token" text not null unique, "clientId" text not null references "oauthClient" ("clientId") on delete cascade, "sessionId" text references "session" ("id") on delete set null, "userId" text not null references "user" ("id") on delete cascade, "referenceId" text, "authorizationCodeId" text, "resources" text, "requestedUserInfoClaims" text, "expiresAt" date not null, "createdAt" date not null, "revoked" date, "rotatedAt" date, "rotationReplayResponse" text, "rotationReplayExpiresAt" date, "authTime" date, "confirmation" text, "scopes" text not null);

CREATE TABLE "oauthAccessToken" ("id" text not null primary key, "token" text not null unique, "clientId" text not null references "oauthClient" ("clientId") on delete cascade, "sessionId" text references "session" ("id") on delete set null, "userId" text references "user" ("id") on delete cascade, "referenceId" text, "authorizationCodeId" text, "resources" text, "requestedUserInfoClaims" text, "refreshId" text references "oauthRefreshToken" ("id") on delete cascade, "expiresAt" date not null, "createdAt" date not null, "revoked" date, "confirmation" text, "scopes" text not null);

CREATE TABLE "oauthConsent" ("id" text not null primary key, "clientId" text not null references "oauthClient" ("clientId") on delete cascade, "userId" text references "user" ("id") on delete cascade, "referenceId" text, "resources" text, "requestedUserInfoClaims" text, "scopes" text not null, "createdAt" date not null, "updatedAt" date not null);

CREATE TABLE "oauthClientAssertion" ("id" text not null primary key, "expiresAt" date not null);

CREATE TABLE invites (
        code TEXT PRIMARY KEY, created_by INTEGER NOT NULL REFERENCES users(id),
        used_by INTEGER REFERENCES users(id), used_at TEXT,
        created_at TEXT NOT NULL DEFAULT (datetime('now'))
      );

CREATE TABLE signup_intents (
        id TEXT PRIMARY KEY, kind TEXT NOT NULL CHECK(kind IN ('claim','invite','open')),
        code_hash TEXT NOT NULL, expires_at INTEGER NOT NULL
      );

CREATE TABLE oauth_usage (
        user_id INTEGER NOT NULL REFERENCES users(id), client_id TEXT NOT NULL,
        label TEXT NOT NULL, last_used_at TEXT NOT NULL DEFAULT (datetime('now')),
        PRIMARY KEY(user_id, client_id)
      );

-- Bootstrap is intentionally the historical USD table: supported old files
-- run this idempotent schema before ordered migrations. v13 below creates the
-- current per-store shape for both new and migrated files.
-- Spec §4.4: the cheapest playable paper printing of each card, replaced
-- wholesale by every refresh. No foreign key: see ingestPrices.
CREATE TABLE card_prices (
        oracle_id TEXT NOT NULL, store TEXT NOT NULL CHECK(store IN ('tcgplayer','cardmarket')),
        currency TEXT NOT NULL CHECK((store = 'tcgplayer' AND currency = 'USD') OR (store = 'cardmarket' AND currency = 'EUR')),
        cents INTEGER NOT NULL CHECK(cents >= 0), set_code TEXT NOT NULL, collector_number TEXT NOT NULL,
        finish TEXT NOT NULL CHECK(finish IN ('nonfoil','foil','etched')), PRIMARY KEY(oracle_id,store)
      );

CREATE TABLE "decks" (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    name TEXT NOT NULL COLLATE NOCASE,
    category TEXT NOT NULL DEFAULT 'theorycrafted' CHECK (category IN ('paper','theorycrafted','archived')),
    parent_id INTEGER REFERENCES decks(id) ON DELETE SET NULL,
    ci_mask INTEGER, color_identity TEXT NOT NULL DEFAULT '', revision INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (datetime('now')), visibility TEXT NOT NULL DEFAULT 'private' CHECK (visibility IN ('private','playgroups','unlisted','public')), slug TEXT, publish_decisions INTEGER NOT NULL DEFAULT 0 CHECK (publish_decisions IN (0, 1)), accept_suggestions INTEGER NOT NULL DEFAULT 0 CHECK (accept_suggestions IN (0, 1)), parent_owner_handle TEXT, parent_slug TEXT, parent_name TEXT, edit_version INTEGER NOT NULL DEFAULT 0, ${DECK_FORMAT}, ${DECK_COVER}, UNIQUE(user_id, name)
  );

CREATE TABLE token_catalog (
      oracle_id TEXT PRIMARY KEY,
      facts_json TEXT NOT NULL CHECK (json_valid(facts_json))
    );

CREATE TABLE card_token_links (
      oracle_id TEXT NOT NULL REFERENCES cards(oracle_id),
      token_oracle_id TEXT NOT NULL REFERENCES token_catalog(oracle_id),
      PRIMARY KEY (oracle_id, token_oracle_id)
    );

CREATE TABLE command_receipts (
        user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        credential TEXT NOT NULL, key_hash TEXT NOT NULL, input_hash TEXT NOT NULL,
        result_json TEXT, expires_at INTEGER NOT NULL,
        PRIMARY KEY(user_id, credential, key_hash)
      );

CREATE TABLE game_launches (
      id TEXT PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
      request_id TEXT NOT NULL, input_hash TEXT NOT NULL, record_json TEXT NOT NULL CHECK(json_valid(record_json)),
      UNIQUE(user_id, request_id)
    );

CREATE TABLE game_stop_jobs (
      id TEXT PRIMARY KEY, target_json TEXT NOT NULL CHECK(json_valid(target_json))
    );

CREATE TABLE playtest_unreadable (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      deck_id INTEGER NOT NULL REFERENCES decks(id) ON DELETE CASCADE,
      user_id INTEGER NOT NULL REFERENCES users(id),
      payload_json TEXT NOT NULL,
      replaced_at TEXT NOT NULL DEFAULT (datetime('now'))
    );

CREATE TABLE game_servers (
      id TEXT PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
      name TEXT NOT NULL, key_hash TEXT NOT NULL UNIQUE, platform TEXT NOT NULL, version TEXT NOT NULL,
      created_at TEXT NOT NULL DEFAULT (datetime('now')), last_seen_at TEXT
    );

CREATE TABLE game_server_pairings (
      code_hash TEXT PRIMARY KEY, key_hash TEXT NOT NULL UNIQUE, name TEXT NOT NULL,
      platform TEXT NOT NULL, version TEXT NOT NULL, expires_at INTEGER NOT NULL,
      requester TEXT NOT NULL
    );

CREATE INDEX idx_ownership_card ON ownership_evidence(oracle_id, id);

CREATE INDEX idx_cards_name ON cards(name);

CREATE UNIQUE INDEX idx_slots_deck_id ON slots(deck_id, id);

-- Composite parent key prevents a card from carrying another deck's tag.
CREATE UNIQUE INDEX idx_tags_deck_id ON tags(deck_id, id);

CREATE INDEX idx_deck_cards_card ON deck_cards(oracle_id);

CREATE INDEX idx_secondary_slots_slot ON deck_card_secondary_slots(deck_id, slot_id, oracle_id);

CREATE INDEX idx_power_assessments_deck ON power_assessments(deck_id, id);

CREATE INDEX idx_log_deck ON log(deck_id, id);

CREATE INDEX idx_log_unreviewed ON log(reviewed_at) WHERE reviewed_at IS NULL;

CREATE INDEX idx_log_cards_card ON log_cards(deck_id, oracle_id);

CREATE INDEX idx_log_cards_log ON log_cards(log_id);

CREATE INDEX idx_memories_scope ON memories(scope, deck_id, status);

CREATE INDEX idx_memory_cards_card ON memory_cards(oracle_id);

CREATE INDEX idx_activity_ts ON activity(id);

CREATE INDEX idx_deck_card_tags_tag ON deck_card_tags(deck_id, tag_id, oracle_id);

CREATE INDEX idx_memories_user ON memories(user_id);

CREATE INDEX idx_document_edits_user ON document_edits(user_id);

CREATE INDEX idx_log_user ON log(user_id);

CREATE INDEX idx_activity_user ON activity(user_id);

CREATE INDEX idx_ownership_evidence_user ON ownership_evidence(user_id);

CREATE INDEX idx_agent_tokens_prefix ON agent_tokens(prefix);

CREATE INDEX idx_agent_tokens_user ON agent_tokens(user_id);

CREATE INDEX "session_userId_idx" on "session" ("userId");

CREATE INDEX "account_userId_idx" on "account" ("userId");

CREATE INDEX "verification_identifier_idx" on "verification" ("identifier");

CREATE INDEX "oauthClient_userId_idx" on "oauthClient" ("userId");

CREATE INDEX "oauthClientResource_clientId_idx" on "oauthClientResource" ("clientId");

CREATE INDEX "oauthClientResource_resourceId_idx" on "oauthClientResource" ("resourceId");

CREATE INDEX "oauthRefreshToken_clientId_idx" on "oauthRefreshToken" ("clientId");

CREATE INDEX "oauthRefreshToken_sessionId_idx" on "oauthRefreshToken" ("sessionId");

CREATE INDEX "oauthRefreshToken_userId_idx" on "oauthRefreshToken" ("userId");

CREATE INDEX "oauthRefreshToken_authorizationCodeId_idx" on "oauthRefreshToken" ("authorizationCodeId");

CREATE INDEX "oauthAccessToken_clientId_idx" on "oauthAccessToken" ("clientId");

CREATE INDEX "oauthAccessToken_sessionId_idx" on "oauthAccessToken" ("sessionId");

CREATE INDEX "oauthAccessToken_userId_idx" on "oauthAccessToken" ("userId");

CREATE INDEX "oauthAccessToken_authorizationCodeId_idx" on "oauthAccessToken" ("authorizationCodeId");

CREATE INDEX "oauthAccessToken_refreshId_idx" on "oauthAccessToken" ("refreshId");

CREATE INDEX "oauthConsent_clientId_idx" on "oauthConsent" ("clientId");

CREATE INDEX "oauthConsent_userId_idx" on "oauthConsent" ("userId");

CREATE UNIQUE INDEX "oauthClientResource_clientId_resourceId_uidx" on "oauthClientResource" ("clientId", "resourceId");

CREATE INDEX idx_card_prices_currency ON card_prices(currency,store,cents);

CREATE UNIQUE INDEX idx_decks_slug ON decks(slug);

CREATE INDEX idx_activity_user_actor ON activity(user_id, actor_label, id);

CREATE INDEX idx_memories_agent ON memories(user_id, author_label) WHERE author_via = 'agent';

CREATE INDEX idx_proposals_agent ON proposals(author_user_id, author_label) WHERE author_via = 'agent';

CREATE INDEX idx_document_edits_agent ON document_edits(user_id, author_label) WHERE author_via = 'agent';

CREATE INDEX idx_log_agent ON log(user_id, author_label) WHERE author_via = 'agent';

CREATE INDEX idx_command_receipts_expiry ON command_receipts(user_id, expires_at);

CREATE INDEX game_servers_user ON game_servers(user_id);

CREATE INDEX game_server_pairings_requester ON game_server_pairings(requester);

CREATE TRIGGER secondary_slot_not_primary
BEFORE INSERT ON deck_card_secondary_slots
WHEN EXISTS (SELECT 1 FROM deck_cards WHERE deck_id = NEW.deck_id AND oracle_id = NEW.oracle_id AND slot_id = NEW.slot_id)
BEGIN SELECT RAISE(ABORT, 'A primary slot cannot also be secondary'); END;

CREATE TRIGGER primary_slot_not_secondary
BEFORE UPDATE OF slot_id ON deck_cards
WHEN EXISTS (SELECT 1 FROM deck_card_secondary_slots WHERE deck_id = NEW.deck_id AND oracle_id = NEW.oracle_id AND slot_id = NEW.slot_id)
BEGIN SELECT RAISE(ABORT, 'A primary slot cannot also be secondary'); END;

CREATE TRIGGER secondary_slot_update_not_primary
BEFORE UPDATE ON deck_card_secondary_slots
WHEN EXISTS (SELECT 1 FROM deck_cards WHERE deck_id = NEW.deck_id AND oracle_id = NEW.oracle_id AND slot_id = NEW.slot_id)
BEGIN SELECT RAISE(ABORT, 'A primary slot cannot also be secondary'); END;

CREATE TRIGGER edit_version_deck_cards_insert AFTER INSERT ON deck_cards
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.deck_id; END;

CREATE TRIGGER edit_version_deck_cards_update AFTER UPDATE ON deck_cards
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.deck_id; END;

CREATE TRIGGER edit_version_deck_cards_delete AFTER DELETE ON deck_cards
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=OLD.deck_id; END;

CREATE TRIGGER edit_version_slots_insert AFTER INSERT ON slots
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.deck_id; END;

CREATE TRIGGER edit_version_slots_update AFTER UPDATE ON slots
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.deck_id; END;

CREATE TRIGGER edit_version_slots_delete AFTER DELETE ON slots
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=OLD.deck_id; END;

CREATE TRIGGER edit_version_tags_insert AFTER INSERT ON tags
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.deck_id; END;

CREATE TRIGGER edit_version_tags_update AFTER UPDATE ON tags
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.deck_id; END;

CREATE TRIGGER edit_version_tags_delete AFTER DELETE ON tags
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=OLD.deck_id; END;

CREATE TRIGGER edit_version_deck_card_tags_insert AFTER INSERT ON deck_card_tags
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.deck_id; END;

CREATE TRIGGER edit_version_deck_card_tags_update AFTER UPDATE ON deck_card_tags
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.deck_id; END;

CREATE TRIGGER edit_version_deck_card_tags_delete AFTER DELETE ON deck_card_tags
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=OLD.deck_id; END;

CREATE TRIGGER edit_version_deck_card_secondary_slots_insert AFTER INSERT ON deck_card_secondary_slots
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.deck_id; END;

CREATE TRIGGER edit_version_deck_card_secondary_slots_update AFTER UPDATE ON deck_card_secondary_slots
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.deck_id; END;

CREATE TRIGGER edit_version_deck_card_secondary_slots_delete AFTER DELETE ON deck_card_secondary_slots
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=OLD.deck_id; END;

CREATE TRIGGER edit_version_briefs_insert AFTER INSERT ON briefs
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.deck_id; END;

CREATE TRIGGER edit_version_briefs_update AFTER UPDATE ON briefs
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.deck_id; END;

CREATE TRIGGER edit_version_briefs_delete AFTER DELETE ON briefs
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=OLD.deck_id; END;

CREATE TRIGGER edit_version_engines_insert AFTER INSERT ON engines
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.deck_id; END;

CREATE TRIGGER edit_version_engines_update AFTER UPDATE ON engines
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.deck_id; END;

CREATE TRIGGER edit_version_engines_delete AFTER DELETE ON engines
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=OLD.deck_id; END;

CREATE TRIGGER edit_version_power_targets_insert AFTER INSERT ON power_targets
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.deck_id; END;

CREATE TRIGGER edit_version_power_targets_update AFTER UPDATE ON power_targets
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.deck_id; END;

CREATE TRIGGER edit_version_power_targets_delete AFTER DELETE ON power_targets
          BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=OLD.deck_id; END;

CREATE TRIGGER edit_version_engine_pieces_insert AFTER INSERT ON engine_pieces
        BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=(SELECT deck_id FROM engines WHERE id=NEW.engine_id); END;

CREATE TRIGGER edit_version_engine_pieces_update AFTER UPDATE ON engine_pieces
        BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=(SELECT deck_id FROM engines WHERE id=NEW.engine_id); END;

CREATE TRIGGER edit_version_engine_pieces_delete AFTER DELETE ON engine_pieces
        BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=(SELECT deck_id FROM engines WHERE id=OLD.engine_id); END;

${EDIT_VERSION_DECKS}

${STOP_HANDOFF}
${GAME_HISTORY}
${GAME_BOARDS}
${GAME_REPORTS}
${DISCOVERY}
${SAFETY}
${PLAYGROUPS}
${COMMENTS}
${PERFORMANCE_INDEXES}
${GAME_REPLAYS}
${TOGETHER}
${LOBBY_BOTS}
`;

/** Thrown when the file on disk is not a supported schema version. */
export class SchemaError extends AppError {}

// Step 22, from 21: the version Josh's local file stored on 2026-12-07
// (STR-17). Delete it, with test/schema/v21.sql, once no database stores 21.
function addGameServers(db: Database) {
    // Self-hosted game servers (docs/self-hosted-server.md). Only SHA-256
    // digests of host keys and pairing codes are stored. A game's server is
    // part of its immutable capture and of the stop handoff target.
    db.exec(`CREATE TABLE IF NOT EXISTS game_servers (
      id TEXT PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
      name TEXT NOT NULL, key_hash TEXT NOT NULL UNIQUE, platform TEXT NOT NULL, version TEXT NOT NULL,
      created_at TEXT NOT NULL DEFAULT (datetime('now')), last_seen_at TEXT
    );
    CREATE INDEX IF NOT EXISTS game_servers_user ON game_servers(user_id);
    CREATE TABLE IF NOT EXISTS game_server_pairings (
      code_hash TEXT PRIMARY KEY, key_hash TEXT NOT NULL UNIQUE, name TEXT NOT NULL,
      platform TEXT NOT NULL, version TEXT NOT NULL, expires_at INTEGER NOT NULL,
      requester TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS game_server_pairings_requester ON game_server_pairings(requester);
    DROP TRIGGER IF EXISTS game_launches_immutable;
    CREATE TRIGGER game_launches_immutable BEFORE UPDATE ON game_launches
      WHEN OLD.id IS NOT NEW.id OR OLD.user_id IS NOT NEW.user_id
        OR OLD.request_id IS NOT NEW.request_id OR OLD.input_hash IS NOT NEW.input_hash
        OR json_extract(OLD.record_json,'$.deck') IS NOT json_extract(NEW.record_json,'$.deck')
        OR json_extract(OLD.record_json,'$.identity') IS NOT json_extract(NEW.record_json,'$.identity')
        OR json_extract(OLD.record_json,'$.server') IS NOT json_extract(NEW.record_json,'$.server')
      BEGIN SELECT RAISE(ABORT, 'Game capture is immutable'); END;`);
}

// Step 23, from 22 (and from 21 after step 22).
function addDiscovery(db: Database) {
  db.exec(DISCOVERY);
  // Decks already Public start now: their creation date is not public (§18.3).
  db.exec("INSERT INTO public_since(deck_id) SELECT id FROM decks WHERE visibility = 'public'");
}

// Step 24, from 23 (and from 21 and 22 after their steps). Names already
// taken are not renamed: one that is reserved or matches the slur list is flagged into the
// admin queue (§19.4), which hides nothing until an admin acts.
function addSafety(db: Database) {
  db.exec(`ALTER TABLE users ADD COLUMN standing TEXT NOT NULL DEFAULT 'active' CHECK (standing IN ('active','suspended','banned'));
    ALTER TABLE users ADD COLUMN age_confirmed_at TEXT;
    ${SAFETY}`);
  const users = db.prepare("SELECT id, handle, display_name FROM users WHERE id > 0 AND deleted_at IS NULL").all() as { id: number; handle: string; display_name: string }[];
  for (const user of users.filter(u => reservedHandle(u.handle) || containsSlur(u.handle) || containsSlur(u.display_name))) {
    const target = Number(db.prepare("INSERT INTO moderation_targets(kind, ref, user_id) VALUES ('profile', ?, ?)").run(user.id, user.id).lastInsertRowid);
    db.prepare("INSERT INTO reports(target_id, reason, note) VALUES (?, 'hate', 'The handle is reserved or the handle or display name matches the slur list')").run(target);
  }
}

// Step 25, from 24 (and earlier after their steps): the Playgroups
// visibility needs the decks CHECK rebuilt. Foreign keys are off during
// openDb's steps, so they are checked here before COMMIT.
// https://www.sqlite.org/lang_altertable.html#making_other_kinds_of_table_schema_changes
function addPlaygroups(db: Database) {
  const table = db.prepare("SELECT sql FROM sqlite_master WHERE type='table' AND name='decks'").get() as { sql: string };
  const sequence = db.prepare("SELECT seq FROM sqlite_sequence WHERE name='decks'").get() as { seq: number } | undefined;
  const dependents = db.prepare("SELECT sql FROM sqlite_master WHERE type IN ('index','trigger') AND tbl_name='decks' AND sql IS NOT NULL").all() as { sql: string }[];
  db.exec(table.sql.replace(/CREATE TABLE ["`]?decks["`]?/, "CREATE TABLE decks_v25").replace("('private','unlisted','public')", "('private','playgroups','unlisted','public')"));
  const columns = (db.prepare("PRAGMA table_info(decks)").all() as { name: string }[]).map(c => `"${c.name}"`).join(",");
  db.exec(`PRAGMA legacy_alter_table = ON; INSERT INTO decks_v25 (${columns}) SELECT ${columns} FROM decks;
    DROP TABLE decks; ALTER TABLE decks_v25 RENAME TO decks; PRAGMA legacy_alter_table = OFF;`);
  if (sequence) db.prepare("UPDATE sqlite_sequence SET seq = ? WHERE name = 'decks'").run(sequence.seq);
  for (const { sql } of dependents) db.exec(sql);
  db.exec(PLAYGROUPS);
  db.exec("INSERT INTO group_since(deck_id, at) SELECT deck_id, at FROM public_since");
  if (db.prepare("PRAGMA foreign_key_check").get()) throw new Error("Step 25 left a foreign key reference");
}

// Step 26, from 25 (and earlier after their steps).
function addComments(db: Database) {
  db.exec(COMMENTS);
}

// Step 27, from 26: a profile banner is one printing's art, stored with its
// artist so the credit never depends on the card's current printing, and
// whether the person chose their display name, since a sign-in provider's
// name (often a real one) shows publicly only once they do (§18.5).
const ART_COLUMNS = ["oracle_id", "printing_id", "art_crop", "artist"];
function addProfileBanner(db: Database) {
  for (const column of ART_COLUMNS) db.exec(`ALTER TABLE users ADD COLUMN banner_${column} TEXT`);
  db.exec("ALTER TABLE users ADD COLUMN name_chosen INTEGER NOT NULL DEFAULT 0");
}

export function openDb(path: string = DEFAULT_DB_PATH): Database {
  if (path !== ":memory:") mkdirSync(dirname(path), { recursive: true });
  const db = new Database(path, { timeout: 5000 });
  try {
    // Reject unrelated files before changing journal mode. This is validation
    // only: the version is re-read under the write lock.
    assertOurs(db, path);
    db.exec("PRAGMA journal_mode = WAL");
    // Off while steps rebuild tables (node:sqlite turns it on by default and
    // SQLite ignores the pragma inside a transaction); on again below.
    db.exec("PRAGMA foreign_keys = OFF");
    db.exec("BEGIN IMMEDIATE");
    try {
      const version = assertOurs(db, path);
      if (version === null) {
        db.exec(SCHEMA);
        db.exec(`INSERT INTO users (id, handle, display_name, is_admin) VALUES (1, 'owner', 'Owner', 1);
          INSERT INTO profile (user_id) VALUES (1);`);
      } else {
        // Each step takes a file from the version before it; assertOurs admits 21 and later.
        const from = Number(version);
        if (from < 22) addGameServers(db);
        if (from < 23) addDiscovery(db);
        if (from < 24) addSafety(db);
        if (from < 25) addPlaygroups(db);
        if (from < 26) addComments(db);
        if (from < 27) addProfileBanner(db);
        if (from < 28) {
          for (const column of ART_COLUMNS) db.exec(`ALTER TABLE users ADD COLUMN avatar_${column} TEXT`);
        }
        if (from < 29) db.exec(GAME_BOARDS);
        if (from < 30) db.exec(`DROP TRIGGER game_launches_stop_handoff; ${STOP_HANDOFF} ${GAME_REPORTS}`);
        if (from < 31) db.exec(PERFORMANCE_INDEXES);
        if (from < 32) db.exec(GAME_HISTORY);
        if (from < 33) db.exec(GAME_REPLAYS);
        if (from < 34) db.exec(`ALTER TABLE log ADD COLUMN ${LOG_SHORTLISTED}`);
        if (from < 35) addSearchNames(db);
      }
      if (Number(version) < 36) {
        db.exec(`CREATE TABLE IF NOT EXISTS printing_catalog (
          id TEXT PRIMARY KEY, oracle_id TEXT NOT NULL, set_code TEXT NOT NULL,
          number TEXT NOT NULL, front INTEGER, back INTEGER, facts TEXT NOT NULL
        ) WITHOUT ROWID;
        CREATE INDEX IF NOT EXISTS printing_card ON printing_catalog(oracle_id);`);
        if (version !== null && !db.prepare("SELECT 1 FROM pragma_table_info('proposal_items') WHERE name='printings'").get()) {
          db.exec(`ALTER TABLE proposal_items RENAME TO old_items;
            ${PROPOSAL_ITEMS}
            INSERT INTO proposal_items (id, proposal_id, action, oracle_id, slot_id, secondary_slot_ids_json,
              to_maybe, reason, group_id, status, resolved_at)
            SELECT id, proposal_id, action, oracle_id, slot_id, secondary_slot_ids_json,
              to_maybe, reason, group_id, status, resolved_at FROM old_items;
            DROP TABLE old_items;
            CREATE INDEX idx_proposal_items_proposal_status ON proposal_items(proposal_id, status);
            ALTER TABLE log_cards RENAME TO old_cards;
            ${LOG_CARDS}
            INSERT INTO log_cards (id, log_id, deck_id, oracle_id, card_name, action, quantity, item_id, reason, before_json)
            SELECT id, log_id, deck_id, oracle_id, card_name, action, quantity, item_id, reason, before_json FROM old_cards;
            DROP TABLE old_cards;
            CREATE INDEX idx_log_cards_card ON log_cards(deck_id, oracle_id);
            CREATE INDEX idx_log_cards_log ON log_cards(log_id);`);
        }
        if (!db.prepare("SELECT 1 FROM pragma_table_info('deck_cards') WHERE name='printings'").get())
          db.exec("ALTER TABLE deck_cards ADD COLUMN printings TEXT NOT NULL DEFAULT '[]'");
      }
      if (version !== null && Number(version) < 37) keepSeenReplayCards(db);
      if (version !== null && Number(version) < 38) { seatModes(db); db.exec(TOGETHER); }
      if (version !== null && Number(version) < 39) addFormats(db);
      if (version !== null && Number(version) < 40) addCovers(db);
      if (version !== null && Number(version) < 41) db.exec(LOBBY_BOTS);
      if (Number(version) < 42) {
        if (version !== null) addSideboards(db);
        for (const table of ["log_cards", "proposal_items"]) db.exec(`ALTER TABLE ${table} ADD COLUMN ${SIDE}`);
        db.exec(GAME_MATCHES);
      }
      if (Number(version) < 43) {
        db.exec("ALTER TABLE game_lobbies ADD COLUMN rules TEXT");
        if (Number(version) >= 38) db.exec(OWN_DECKS);
      }
      if (Number(version) < 44) addGameRecords(db);
      if (version !== String(SCHEMA_VERSION))
        db.prepare("INSERT INTO meta (key, value) VALUES ('schema_version', ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
          .run(String(SCHEMA_VERSION));
      db.exec("COMMIT");
    } catch (error) { db.exec("ROLLBACK"); throw error; }
    db.exec("PRAGMA foreign_keys = ON");
  } catch (error) { db.close(); throw error; }
  return db;
}

// Step 42, from 41: room for a sideboard. The count's CHECK changes, so the
// table is rebuilt; the old one goes before the new one takes its name, which
// keeps the tags and slots that refer to it. Anything unexpected rolls back.
// https://www.sqlite.org/lang_altertable.html#making_other_kinds_of_table_schema_changes
function addSideboards(db: Database) {
  const triggers = db.prepare("SELECT name, sql FROM sqlite_master WHERE type = 'trigger' AND instr(sql, 'deck_cards')").all() as { name: string; sql: string }[];
  if (triggers.length !== 6) throw new Error(`Step 42 expected 6 triggers on deck cards and found ${triggers.length}`);
  const index = db.prepare("SELECT sql FROM sqlite_master WHERE name = 'idx_deck_cards_card'").get() as { sql: string };
  const versions = () => JSON.stringify(db.prepare("SELECT id, revision, edit_version FROM decks ORDER BY id").all());
  const broken = () => JSON.stringify(db.prepare("PRAGMA foreign_key_check").all());
  const before = versions(), brokenBefore = broken();
  const columns = "deck_id, oracle_id, slot_id, role, maybe, maybe_note, quantity, added_at, printings";
  for (const { name } of triggers) db.exec(`DROP TRIGGER ${name}`);
  db.exec(`${deckCards("deck_cards_new")} INSERT INTO deck_cards_new (${columns}) SELECT ${columns} FROM deck_cards;`);
  for (const [a, b] of [["deck_cards", "deck_cards_new"], ["deck_cards_new", "deck_cards"]])
    if (db.prepare(`SELECT ${columns} FROM ${a} EXCEPT SELECT ${columns} FROM ${b}`).get()) throw new Error("Step 42 changed a deck's card");
  db.exec("DROP TABLE deck_cards; ALTER TABLE deck_cards_new RENAME TO deck_cards;");
  db.exec(index.sql);
  for (const { sql } of triggers) db.exec(sql);
  for (const child of ["deck_card_tags", "deck_card_secondary_slots"])
    if (db.prepare(`SELECT 1 FROM ${child} t WHERE NOT EXISTS (SELECT 1 FROM deck_cards c WHERE c.deck_id = t.deck_id AND c.oracle_id = t.oracle_id)`).get())
      throw new Error(`Step 42 left ${child} without its card`);
  if (versions() !== before) throw new Error("Step 42 changed a deck's revision");
  if (broken() !== brokenBefore) throw new Error("Step 42 left a foreign key reference");
  const integrity = db.prepare("PRAGMA integrity_check").get() as { integrity_check: string };
  if (integrity.integrity_check !== "ok") throw new Error(`Step 42 failed its integrity check: ${integrity.integrity_check}`);
}

// Step 40, from 39: each card's rarity, unknown until the next full card
// refresh, and the colours of decks in formats without commanders, as
// `recomputeIdentity` reads them.
function addCovers(db: Database) {
  db.exec(`ALTER TABLE cards ADD COLUMN ${CARD_RARITY}`);
  const letter = (c: string) => `iif(EXISTS (SELECT 1 FROM deck_cards dc JOIN cards c ON c.oracle_id = dc.oracle_id WHERE dc.deck_id = decks.id AND dc.maybe = 0
    AND ${FRONT_TYPE} NOT LIKE '%Land%' AND instr(c.color_identity, '${c}')), '${c}', '')`;
  db.prepare(`UPDATE decks SET ci_mask = NULL, color_identity = ${[..."WUBRG"].map(letter).join(" || ")} WHERE format IN (SELECT value FROM json_each(?))`)
    .run(JSON.stringify(FORMATS.filter((format) => !format.commanders).map((format) => format.id)));
}

// Step 39, from 38: a deck's and a game's format, a deck's cover, and each card's status in every
// format as Scryfall's own object. Until the next full card refresh only
// Commander's is known, so the other keys stay missing (formats.ts).
function addFormats(db: Database) {
  db.exec(`ALTER TABLE decks ADD COLUMN ${DECK_FORMAT}; ALTER TABLE decks ADD COLUMN ${DECK_COVER};
    ALTER TABLE log ADD COLUMN ${LOG_FORMAT};
    DROP TRIGGER edit_version_decks; ${EDIT_VERSION_DECKS}
    ALTER TABLE cards ADD COLUMN ${CARD_LEGALITIES};
    UPDATE cards SET legalities = json_object('commander', commander_legality);
    UPDATE game_launches SET record_json = json_set(record_json, '$.format', '${DEFAULT_FORMAT.id}');
    ALTER TABLE cards DROP COLUMN commander_legality;`);
}

// Step 35, from 34: each card's name as people type it (card-names.ts), which
// a search by name reads. Ingest keeps it from then on.
function addSearchNames(db: Database) {
  db.exec("ALTER TABLE cards ADD COLUMN search_name TEXT NOT NULL DEFAULT ''");
  const set = db.prepare("UPDATE cards SET search_name = ? WHERE oracle_id = ?");
  for (const card of db.prepare("SELECT oracle_id, name FROM cards").all() as { oracle_id: string; name: string }[])
    set.run(searchName(card.name), card.oracle_id);
}

// A file that already holds tables must say it is version 21 to this one;
// otherwise this refuses before writing anything, rather than adding
// tables beside ones nothing here can read. Returns null for a new file.
function assertOurs(db: Database, path: string) {
  const tables = db.prepare("SELECT COUNT(*) n FROM sqlite_master WHERE type = 'table'").get() as {
    n: number;
  };
  if (!tables.n) return null; // a new file
  let found: string | null = null;
  try {
    found =
      (db.prepare("SELECT value FROM meta WHERE key = 'schema_version'").get() as
        | { value: string }
        | undefined)?.value ?? null;
  } catch {
    /* no meta table at all */
  }
  if (found !== null && /^\d+$/.test(found) && Number(found) >= 21 && Number(found) <= SCHEMA_VERSION) return found;
  throw new SchemaError(
    `${path} is not a database this version of the deck builder can open ` +
      `(it reports schema ${found ?? "unknown"}; this version uses ${SCHEMA_VERSION}). ` +
      `It was left untouched. Set DECKBUILDER_DB to another file to start fresh.`,
  );
}

// Savepoints, not BEGIN, so domain operations compose: a withTransaction
// function may freely call another one (BEGIN cannot nest and throws). An
// inner failure rolls back only the inner writes; whether the outer work
// survives is decided by whoever catches the error.
type Transaction = { depth: number; pending: Array<() => void> };
const transactions = new WeakMap<Database, Transaction>();

/** Queue a notification only after the outermost savepoint commits.
 * A rolled-back savepoint discards its own notifications and its children's. */
export function afterCommit(db: Database, notify: () => void): void {
  const tx = transactions.get(db);
  if (tx) tx.pending.push(notify);
  else queueMicrotask(notify);
}

export function withTransaction<T>(db: Database, fn: () => T): T {
  const parent = transactions.get(db);
  const depth = parent?.depth ?? 0;
  const name = `tx_${depth}`;
  db.exec(`SAVEPOINT ${name}`);
  const tx: Transaction = { depth: depth + 1, pending: [] };
  transactions.set(db, tx);
  let result: T;
  try {
    result = fn();
    db.exec(`RELEASE ${name}`);
  } catch (e) {
    // ROLLBACK TO undoes the writes but keeps the savepoint on the stack;
    // RELEASE pops it so the connection is clean for the next caller.
    db.exec(`ROLLBACK TO ${name}`);
    db.exec(`RELEASE ${name}`);
    throw e;
  } finally {
    if (parent) transactions.set(db, parent);
    else transactions.delete(db);
  }
  for (const notify of tx.pending) afterCommit(db, notify);
  return result;
}

// ---------- settings (per-user key/value) ----------

export function getSetting(db: Database, actor: Actor, key: string): string | null {
  const row = db.prepare("SELECT value FROM user_settings WHERE user_id = ? AND key = ?").get(actor.user_id, key) as
    | { value: string }
    | undefined;
  return row?.value ?? null;
}

export function setSetting(db: Database, actor: Actor, key: string, value: string): void {
  db.prepare(
    "INSERT INTO user_settings (user_id, key, value) VALUES (?, ?, ?) ON CONFLICT(user_id, key) DO UPDATE SET value = excluded.value",
  ).run(actor.user_id, key, value);
}

export function normalizeName(name: string): string {
  return name.trim().toLowerCase().normalize("NFC");
}
