-- The MCP integration (SRS 8). Only new tables, so the previous release keeps working.

-- One key per account, stored hashed. Its id stamps the rows it writes, in the
-- same columns a device id goes.
CREATE TABLE mcp_keys (
    user_id CHAR(36) CHARACTER SET ascii NOT NULL PRIMARY KEY,
    id CHAR(36) CHARACTER SET ascii NOT NULL,
    key_hash BINARY(32) NOT NULL UNIQUE,
    hint VARCHAR(8) CHARACTER SET ascii NOT NULL,
    created_at BIGINT NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);

-- Apart from the key, so that rotating it keeps them.
CREATE TABLE mcp_settings (
    user_id CHAR(36) CHARACTER SET ascii NOT NULL PRIMARY KEY,
    -- A JSON array of tool names.
    tools VARCHAR(255) CHARACTER SET ascii NOT NULL,
    default_notebook_id CHAR(36) CHARACTER SET ascii,
    max_note_bytes BIGINT NOT NULL,
    writes_per_minute BIGINT NOT NULL,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);

-- A notebook without a row here can be read and written. No foreign key to the
-- notebooks: a purge must not be held back by a permission.
CREATE TABLE mcp_restrictions (
    user_id CHAR(36) CHARACTER SET ascii NOT NULL,
    notebook_id CHAR(36) CHARACTER SET ascii NOT NULL,
    can_read BOOLEAN NOT NULL,
    can_write BOOLEAN NOT NULL,
    PRIMARY KEY (user_id, notebook_id),
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);

-- Every write made with the key (FR-MCP-09). Never the text of a note.
CREATE TABLE mcp_activity (
    id BIGINT NOT NULL AUTO_INCREMENT PRIMARY KEY,
    user_id CHAR(36) CHARACTER SET ascii NOT NULL,
    at BIGINT NOT NULL,
    tool VARCHAR(32) CHARACTER SET ascii NOT NULL,
    note_id CHAR(36) CHARACTER SET ascii,
    -- The note's title, or the new notebook's name.
    title VARCHAR(200) NOT NULL,
    INDEX mcp_activity_user (user_id, at),
    -- For the purge, which deletes by age alone.
    INDEX mcp_activity_at (at),
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;
