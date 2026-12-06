-- SRS 4.4. Ids are the UUIDs the devices generate, as text.
-- Server-side times are Unix seconds; the times a device sends are kept as sent (ISO 8601).

CREATE TABLE users (
    id CHAR(36) CHARACTER SET ascii NOT NULL PRIMARY KEY,
    email VARCHAR(254) NOT NULL UNIQUE,
    password_hash VARCHAR(255) CHARACTER SET ascii NOT NULL,
    created_at BIGINT NOT NULL
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE devices (
    id CHAR(36) CHARACTER SET ascii NOT NULL PRIMARY KEY,
    user_id CHAR(36) CHARACTER SET ascii NOT NULL,
    name VARCHAR(100) NOT NULL,
    created_at BIGINT NOT NULL,
    last_seen_at BIGINT NOT NULL,
    revoked BOOLEAN NOT NULL DEFAULT FALSE,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE refresh_tokens (
    token_hash BINARY(32) NOT NULL PRIMARY KEY,
    device_id CHAR(36) CHARACTER SET ascii NOT NULL,
    expires_at BIGINT NOT NULL,
    FOREIGN KEY (device_id) REFERENCES devices (id) ON DELETE CASCADE
);

CREATE TABLE rev_counter (
    user_id CHAR(36) CHARACTER SET ascii NOT NULL PRIMARY KEY,
    rev BIGINT NOT NULL DEFAULT 0,
    -- The highest revision of any purged tombstone; older clients must resync.
    purged_rev BIGINT NOT NULL DEFAULT 0,
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
);

-- Each field group keeps the revision and the device that last wrote it (SRS 6.1).
CREATE TABLE notebooks (
    id CHAR(36) CHARACTER SET ascii NOT NULL PRIMARY KEY,
    user_id CHAR(36) CHARACTER SET ascii NOT NULL,
    name VARCHAR(100) NOT NULL,
    position VARCHAR(1024) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    color VARCHAR(32),
    is_default BOOLEAN NOT NULL DEFAULT FALSE,
    created_at VARCHAR(40) CHARACTER SET ascii NOT NULL,
    updated_at VARCHAR(40) CHARACTER SET ascii NOT NULL,
    deleted_at VARCHAR(40) CHARACTER SET ascii,
    purge_at BIGINT,
    rev BIGINT NOT NULL,
    updated_by_device CHAR(36) CHARACTER SET ascii NOT NULL,
    name_rev BIGINT NOT NULL,
    name_device CHAR(36) CHARACTER SET ascii NOT NULL,
    position_rev BIGINT NOT NULL,
    position_device CHAR(36) CHARACTER SET ascii NOT NULL,
    color_rev BIGINT NOT NULL,
    color_device CHAR(36) CHARACTER SET ascii NOT NULL,
    lifecycle_rev BIGINT NOT NULL,
    lifecycle_device CHAR(36) CHARACTER SET ascii NOT NULL,
    INDEX notebooks_pull (user_id, rev),
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE
) DEFAULT CHARSET = utf8mb4;

CREATE TABLE notes (
    id CHAR(36) CHARACTER SET ascii NOT NULL PRIMARY KEY,
    user_id CHAR(36) CHARACTER SET ascii NOT NULL,
    notebook_id CHAR(36) CHARACTER SET ascii NOT NULL,
    title VARCHAR(200) NOT NULL,
    body MEDIUMTEXT NOT NULL,
    position VARCHAR(1024) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    pinned BOOLEAN NOT NULL DEFAULT FALSE,
    origin VARCHAR(16) CHARACTER SET ascii NOT NULL DEFAULT 'desktop',
    created_at VARCHAR(40) CHARACTER SET ascii NOT NULL,
    updated_at VARCHAR(40) CHARACTER SET ascii NOT NULL,
    deleted_at VARCHAR(40) CHARACTER SET ascii,
    purge_at BIGINT,
    rev BIGINT NOT NULL,
    updated_by_device CHAR(36) CHARACTER SET ascii NOT NULL,
    content_rev BIGINT NOT NULL,
    content_device CHAR(36) CHARACTER SET ascii NOT NULL,
    placement_rev BIGINT NOT NULL,
    placement_device CHAR(36) CHARACTER SET ascii NOT NULL,
    flags_rev BIGINT NOT NULL,
    flags_device CHAR(36) CHARACTER SET ascii NOT NULL,
    lifecycle_rev BIGINT NOT NULL,
    lifecycle_device CHAR(36) CHARACTER SET ascii NOT NULL,
    INDEX notes_pull (user_id, rev),
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE,
    -- No cascade: removing a notebook must never silently take note text with it.
    -- Deleting an account therefore needs its notes deleted first.
    FOREIGN KEY (notebook_id) REFERENCES notebooks (id)
) DEFAULT CHARSET = utf8mb4;

-- Change ids already handled, so a retried push does nothing (SRS 6.2).
CREATE TABLE processed_changes (
    device_id CHAR(36) CHARACTER SET ascii NOT NULL,
    change_id CHAR(36) CHARACTER SET ascii NOT NULL,
    outcome VARCHAR(16) CHARACTER SET ascii NOT NULL,
    rev BIGINT NOT NULL,
    processed_at BIGINT NOT NULL,
    PRIMARY KEY (device_id, change_id),
    FOREIGN KEY (device_id) REFERENCES devices (id) ON DELETE CASCADE
);
