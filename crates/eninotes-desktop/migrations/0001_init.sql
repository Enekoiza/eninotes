-- SRS 4.2. `rev` stays NULL and `outbox` stays empty until sync (M3).
CREATE TABLE notebooks (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    position TEXT NOT NULL,
    color TEXT,
    is_default INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT,
    rev INTEGER
);

CREATE UNIQUE INDEX notebooks_one_default ON notebooks (is_default) WHERE is_default = 1;

CREATE TABLE notes (
    -- A stable row number for the search index: VACUUM may renumber implicit rowids.
    seq INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    notebook_id TEXT NOT NULL REFERENCES notebooks (id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    position TEXT NOT NULL,
    pinned INTEGER NOT NULL DEFAULT 0,
    origin TEXT NOT NULL DEFAULT 'desktop',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted_at TEXT,
    rev INTEGER
);

CREATE INDEX notes_board ON notes (notebook_id, pinned DESC, position);

CREATE TABLE outbox (
    seq INTEGER PRIMARY KEY,
    entity TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    fields TEXT NOT NULL,
    base_rev INTEGER,
    queued_at TEXT NOT NULL
);

CREATE TABLE sync_state (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);
