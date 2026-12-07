-- The key of the claude.ai connector (SRS 8). A table of its own, so that the
-- previous release keeps working and either key is revoked on its own.
CREATE TABLE mcp_remote_keys (
    user_id CHAR(36) CHARACTER SET ascii NOT NULL PRIMARY KEY,
    id CHAR(36) CHARACTER SET ascii NOT NULL,
    key_hash BINARY(32) NOT NULL UNIQUE,
    hint VARCHAR(8) CHARACTER SET ascii NOT NULL,
    created_at BIGINT NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);
