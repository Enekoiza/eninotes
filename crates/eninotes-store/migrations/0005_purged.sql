-- A row the user purged while the server had not yet heard of its deletion is
-- hidden, and removed for good once nothing of it is left to send.
ALTER TABLE notes ADD COLUMN purged INTEGER NOT NULL DEFAULT 0;
ALTER TABLE notebooks ADD COLUMN purged INTEGER NOT NULL DEFAULT 0;
