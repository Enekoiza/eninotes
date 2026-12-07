-- Whether the write was made with the key of the claude.ai connector (SRS 8),
-- so that its writes can be told apart from those of the user's own machines.
-- A default, so the previous release, which only has the local key, still inserts.
ALTER TABLE mcp_activity ADD COLUMN remote BOOLEAN NOT NULL DEFAULT FALSE;
