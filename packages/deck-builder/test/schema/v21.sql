-- A version 21 file: the sqlite_master text of a new file made by da576de8d,
-- the last schema-21 commit, with its seeded rows. The start from 21 is tested
-- with it (src/db.ts addGameServers); delete both together.
-- Made from openDb(":memory:") there: tables, then indexes, then triggers.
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
  commander_legality TEXT NOT NULL,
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
, artist TEXT);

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

CREATE TABLE deck_cards (
  deck_id   INTEGER NOT NULL REFERENCES decks(id) ON DELETE CASCADE,
  oracle_id TEXT NOT NULL REFERENCES cards(oracle_id),
  slot_id   INTEGER REFERENCES slots(id) ON DELETE SET NULL,
  role      TEXT NOT NULL DEFAULT 'card' CHECK (role IN ('card', 'commander', 'companion')),
  -- The maybe list (spec §5.4): considered for the deck but not in the 100.
  -- A flag rather than a role or a slot because it is orthogonal to both — a
  -- parked card keeps the slot it would fill and the tags describing it.
  maybe     INTEGER NOT NULL DEFAULT 0,
  -- Why a card was shortlisted. Free text, linted on write (spec §10.5).
  maybe_note TEXT NOT NULL DEFAULT '',
  quantity  INTEGER NOT NULL DEFAULT 1 CHECK (quantity >= 1),
  added_at  TEXT NOT NULL DEFAULT (datetime('now')),
  PRIMARY KEY (deck_id, oracle_id)
);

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

CREATE TABLE engine_pieces (
  engine_id INTEGER NOT NULL REFERENCES engines(id) ON DELETE CASCADE,
  oracle_id TEXT NOT NULL REFERENCES cards(oracle_id),
  note      TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (engine_id, oracle_id)
);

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

CREATE TABLE proposal_items (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  proposal_id INTEGER NOT NULL REFERENCES proposals(id) ON DELETE CASCADE,
  action      TEXT NOT NULL CHECK (action IN ('add', 'cut')),
  oracle_id   TEXT NOT NULL REFERENCES cards(oracle_id),
  slot_id     INTEGER,
  secondary_slot_ids_json TEXT,
  -- Spec §8.1: an accepted cut moves the card to the maybe list instead of
  -- out of the deck. Only ever set on a cut.
  to_maybe    INTEGER NOT NULL DEFAULT 0 CHECK (to_maybe IN (0, 1)),
  reason      TEXT NOT NULL,
  group_id    TEXT,
  status      TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'accepted', 'rejected')),
  resolved_at TEXT
);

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
, user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id), author_user_id INTEGER NOT NULL DEFAULT 1 REFERENCES users(id), author_via TEXT NOT NULL DEFAULT 'ui' CHECK (author_via IN ('ui','agent')), author_label TEXT NOT NULL DEFAULT 'ui', hidden INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0, 1)));

CREATE TABLE log_cards (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  log_id     INTEGER NOT NULL REFERENCES log(id) ON DELETE CASCADE,
  deck_id    INTEGER NOT NULL,
  oracle_id  TEXT NOT NULL,
  card_name  TEXT NOT NULL,
  -- The change in question. For a rejection it is what was proposed and not
  -- done; for every other kind it is what was applied.
  action     TEXT NOT NULL CHECK (action IN ('add', 'cut', 'role')),
  quantity   INTEGER NOT NULL DEFAULT 1,
  item_id    INTEGER,
  -- The proposer's reason for this item, kept beside the ruling.
  reason     TEXT NOT NULL DEFAULT '',
  -- Undo payload: for a cut, how the row looked before; for a role change,
  -- the role it had.
  before_json TEXT
);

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
  , needs_handle INTEGER NOT NULL DEFAULT 0);

CREATE TABLE "profile" (
      user_id INTEGER PRIMARY KEY REFERENCES users(id), body_md TEXT NOT NULL DEFAULT '',
      updated_at TEXT NOT NULL DEFAULT (datetime('now'))
    );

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
    created_at TEXT NOT NULL DEFAULT (datetime('now')), visibility TEXT NOT NULL DEFAULT 'private' CHECK (visibility IN ('private','unlisted','public')), slug TEXT, publish_decisions INTEGER NOT NULL DEFAULT 0 CHECK (publish_decisions IN (0, 1)), accept_suggestions INTEGER NOT NULL DEFAULT 0 CHECK (accept_suggestions IN (0, 1)), parent_owner_handle TEXT, parent_slug TEXT, parent_name TEXT, edit_version INTEGER NOT NULL DEFAULT 0, UNIQUE(user_id, name)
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

CREATE INDEX idx_ownership_card ON ownership_evidence(oracle_id, id);

CREATE INDEX idx_cards_name ON cards(name);

CREATE UNIQUE INDEX idx_slots_deck_id ON slots(deck_id, id);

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

CREATE TRIGGER edit_version_decks AFTER UPDATE OF name,category,parent_id,visibility,publish_decisions ON decks
      BEGIN UPDATE decks SET edit_version=edit_version+1 WHERE id=NEW.id; END;

CREATE TRIGGER game_launches_immutable BEFORE UPDATE ON game_launches
      WHEN OLD.id IS NOT NEW.id OR OLD.user_id IS NOT NEW.user_id
        OR OLD.request_id IS NOT NEW.request_id OR OLD.input_hash IS NOT NEW.input_hash
        OR json_extract(OLD.record_json,'$.deck') IS NOT json_extract(NEW.record_json,'$.deck')
        OR json_extract(OLD.record_json,'$.identity') IS NOT json_extract(NEW.record_json,'$.identity')
      BEGIN SELECT RAISE(ABORT, 'Game capture is immutable'); END;

CREATE TRIGGER game_launches_stop_handoff BEFORE DELETE ON game_launches
      WHEN json_extract(OLD.record_json,'$.consumers_stopped') IS NOT 1
      BEGIN INSERT INTO game_stop_jobs(id,target_json)
        VALUES(OLD.id,json_object('id',OLD.id,'identity',json_extract(OLD.record_json,'$.identity')))
        ON CONFLICT(id) DO NOTHING;
      END;
INSERT INTO users (id, handle, display_name, is_admin) VALUES (1, 'owner', 'Owner', 1);
INSERT INTO profile (user_id) VALUES (1);
INSERT INTO meta (key, value) VALUES ('schema_version', '21');
