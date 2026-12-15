CREATE TABLE service_epoch (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    instance TEXT NOT NULL
) STRICT;

CREATE TABLE inboxes (
    id INTEGER PRIMARY KEY,
    family TEXT NOT NULL CHECK (family IN ('codex', 'hermes')),
    session_ref TEXT NOT NULL,
    UNIQUE (family, session_ref)
) STRICT;

CREATE TABLE bindings (
    id TEXT PRIMARY KEY,
    launch_ref TEXT NOT NULL UNIQUE,
    family TEXT NOT NULL,
    selected_ref TEXT,
    inbox_id INTEGER UNIQUE REFERENCES inboxes(id),
    peer_id INTEGER NOT NULL REFERENCES inboxes(id),
    generation INTEGER NOT NULL CHECK (generation > 0),
    phase TEXT NOT NULL CHECK (phase IN ('pending', 'active', 'revoked')),
    ticket_digest TEXT NOT NULL UNIQUE,
    ticket_expires_at INTEGER NOT NULL,
    spent INTEGER NOT NULL DEFAULT 0 CHECK (spent IN (0, 1)),
    grant_digest TEXT UNIQUE,
    grant_expires_at INTEGER,
    CHECK (inbox_id IS NULL OR inbox_id <> peer_id)
) STRICT;

CREATE TABLE receipt_observers (
    id TEXT PRIMARY KEY,
    binding_id TEXT NOT NULL REFERENCES bindings(id),
    generation INTEGER NOT NULL,
    native_turn_ref TEXT NOT NULL,
    grant_digest TEXT NOT NULL UNIQUE,
    expires_at INTEGER NOT NULL,
    closed INTEGER NOT NULL DEFAULT 0 CHECK (closed IN (0, 1)),
    UNIQUE (binding_id, generation, native_turn_ref)
) STRICT;

CREATE UNIQUE INDEX one_open_turn
ON receipt_observers(binding_id, generation) WHERE closed = 0;

CREATE TABLE send_requests (
    seq INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    binding_id TEXT NOT NULL REFERENCES bindings(id),
    generation INTEGER NOT NULL,
    sender_id INTEGER NOT NULL REFERENCES inboxes(id),
    recipient_id INTEGER NOT NULL REFERENCES inboxes(id),
    operation_id TEXT NOT NULL,
    text TEXT NOT NULL,
    reason TEXT NOT NULL,
    payload_digest TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('pending', 'approved', 'denied', 'expired', 'invalidated')),
    UNIQUE (binding_id, generation, operation_id)
) STRICT;

CREATE INDEX pending_sends ON send_requests(state, seq, expires_at);

CREATE TABLE messages (
    seq INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    confirmation_id TEXT NOT NULL UNIQUE REFERENCES send_requests(id),
    sender_id INTEGER NOT NULL REFERENCES inboxes(id),
    recipient_id INTEGER NOT NULL REFERENCES inboxes(id),
    created_at INTEGER NOT NULL
) STRICT;

CREATE INDEX recipient_messages ON messages(recipient_id, seq);

CREATE TABLE fetch_attempts (
    id TEXT PRIMARY KEY,
    message_id TEXT NOT NULL REFERENCES messages(id),
    recipient_id INTEGER NOT NULL REFERENCES inboxes(id),
    binding_id TEXT NOT NULL REFERENCES bindings(id),
    generation INTEGER NOT NULL,
    observer_id TEXT REFERENCES receipt_observers(id),
    native_turn_ref TEXT,
    operation_id TEXT NOT NULL,
    payload_digest TEXT NOT NULL,
    nonce_digest TEXT NOT NULL,
    UNIQUE (binding_id, generation, operation_id),
    CHECK ((observer_id IS NULL) = (native_turn_ref IS NULL))
) STRICT;

CREATE INDEX fetch_message ON fetch_attempts(message_id);

CREATE TABLE receipts (
    id TEXT PRIMARY KEY,
    attempt_id TEXT NOT NULL UNIQUE REFERENCES fetch_attempts(id),
    observer_id TEXT NOT NULL REFERENCES receipt_observers(id),
    message_id TEXT NOT NULL REFERENCES messages(id),
    recipient_id INTEGER NOT NULL REFERENCES inboxes(id),
    call_ref TEXT NOT NULL,
    basis TEXT NOT NULL CHECK (basis IN ('runtime_confirm', 'turn_evidence')),
    UNIQUE (message_id, recipient_id),
    UNIQUE (observer_id, call_ref)
) STRICT;

CREATE TABLE delivery_events (
    id INTEGER PRIMARY KEY,
    message_id TEXT NOT NULL REFERENCES messages(id),
    at INTEGER NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('sent', 'fetched', 'received')),
    attempt_id TEXT REFERENCES fetch_attempts(id),
    basis TEXT CHECK (basis IN ('runtime_confirm', 'turn_evidence'))
) STRICT;

CREATE INDEX message_trail ON delivery_events(message_id, id);

CREATE TABLE operations (
    scope TEXT NOT NULL,
    operation_id TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    result TEXT NOT NULL,
    PRIMARY KEY (scope, operation_id)
) STRICT;

CREATE TABLE audit_events (
    id INTEGER PRIMARY KEY,
    request_id TEXT NOT NULL UNIQUE,
    at INTEGER NOT NULL,
    event TEXT NOT NULL,
    actor TEXT NOT NULL,
    binding_id TEXT,
    generation INTEGER,
    target_id TEXT,
    outcome TEXT NOT NULL
) STRICT;
