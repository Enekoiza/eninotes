-- The outbox holds one row per row of data that has changes the server has not
-- seen. `fields` lists the field groups that moved, as a JSON object such as
-- {"content":1,"placement":1}, or {"create":1} for a row the server has never
-- had; the values themselves are read from the row when the change is sent.
-- Triggers keep it, so that no way of editing the data can skip the queue.
-- Applying what the server sent sets 'applying' in sync_state to stay silent.
ALTER TABLE outbox ADD COLUMN change_id TEXT;
-- Set when a row whose create was already asked for is edited again: the
-- create keeps its change id, so that a retry is recognised by the server, and
-- whatever was typed since goes out afterwards as an edit.
ALTER TABLE outbox ADD COLUMN edited_since_sent INTEGER NOT NULL DEFAULT 0;
CREATE UNIQUE INDEX outbox_row ON outbox (entity, entity_id);

CREATE TRIGGER notes_outbox_insert AFTER INSERT ON notes
WHEN NOT EXISTS (SELECT 1 FROM sync_state WHERE key = 'applying')
BEGIN
    INSERT INTO outbox (entity, entity_id, fields, base_rev, queued_at)
    VALUES ('note', new.id, '{"create":1}', new.rev, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    ON CONFLICT (entity, entity_id)
    DO UPDATE SET fields = json_patch(fields, '{"create":1}'),
        edited_since_sent = (json_extract(fields, '$.create') IS NOT NULL AND change_id IS NOT NULL)
            OR edited_since_sent,
        change_id = CASE WHEN json_extract(fields, '$.create') IS NOT NULL THEN change_id END;
END;

CREATE TRIGGER notes_outbox_content AFTER UPDATE OF title, body ON notes
WHEN NOT EXISTS (SELECT 1 FROM sync_state WHERE key = 'applying')
    AND (new.title IS NOT old.title OR new.body IS NOT old.body)
BEGIN
    INSERT INTO outbox (entity, entity_id, fields, base_rev, queued_at)
    VALUES ('note', new.id, '{"content":1}', new.rev, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    ON CONFLICT (entity, entity_id)
    DO UPDATE SET fields = json_patch(fields, '{"content":1}'),
        edited_since_sent = (json_extract(fields, '$.create') IS NOT NULL AND change_id IS NOT NULL)
            OR edited_since_sent,
        change_id = CASE WHEN json_extract(fields, '$.create') IS NOT NULL THEN change_id END;
END;

CREATE TRIGGER notes_outbox_placement AFTER UPDATE OF notebook_id, position ON notes
WHEN NOT EXISTS (SELECT 1 FROM sync_state WHERE key = 'applying')
    AND (new.notebook_id IS NOT old.notebook_id OR new.position IS NOT old.position)
BEGIN
    INSERT INTO outbox (entity, entity_id, fields, base_rev, queued_at)
    VALUES ('note', new.id, '{"placement":1}', new.rev, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    ON CONFLICT (entity, entity_id)
    DO UPDATE SET fields = json_patch(fields, '{"placement":1}'),
        edited_since_sent = (json_extract(fields, '$.create') IS NOT NULL AND change_id IS NOT NULL)
            OR edited_since_sent,
        change_id = CASE WHEN json_extract(fields, '$.create') IS NOT NULL THEN change_id END;
END;

CREATE TRIGGER notes_outbox_flags AFTER UPDATE OF pinned ON notes
WHEN NOT EXISTS (SELECT 1 FROM sync_state WHERE key = 'applying')
    AND new.pinned IS NOT old.pinned
BEGIN
    INSERT INTO outbox (entity, entity_id, fields, base_rev, queued_at)
    VALUES ('note', new.id, '{"flags":1}', new.rev, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    ON CONFLICT (entity, entity_id)
    DO UPDATE SET fields = json_patch(fields, '{"flags":1}'),
        edited_since_sent = (json_extract(fields, '$.create') IS NOT NULL AND change_id IS NOT NULL)
            OR edited_since_sent,
        change_id = CASE WHEN json_extract(fields, '$.create') IS NOT NULL THEN change_id END;
END;

CREATE TRIGGER notes_outbox_lifecycle AFTER UPDATE OF deleted_at ON notes
WHEN NOT EXISTS (SELECT 1 FROM sync_state WHERE key = 'applying')
    AND new.deleted_at IS NOT old.deleted_at
BEGIN
    INSERT INTO outbox (entity, entity_id, fields, base_rev, queued_at)
    VALUES ('note', new.id, '{"lifecycle":1}', new.rev, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    ON CONFLICT (entity, entity_id)
    DO UPDATE SET fields = json_patch(fields, '{"lifecycle":1}'),
        edited_since_sent = (json_extract(fields, '$.create') IS NOT NULL AND change_id IS NOT NULL)
            OR edited_since_sent,
        change_id = CASE WHEN json_extract(fields, '$.create') IS NOT NULL THEN change_id END;
END;

CREATE TRIGGER notebooks_outbox_insert AFTER INSERT ON notebooks
WHEN NOT EXISTS (SELECT 1 FROM sync_state WHERE key = 'applying')
BEGIN
    INSERT INTO outbox (entity, entity_id, fields, base_rev, queued_at)
    VALUES ('notebook', new.id, '{"create":1}', new.rev, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    ON CONFLICT (entity, entity_id)
    DO UPDATE SET fields = json_patch(fields, '{"create":1}'),
        edited_since_sent = (json_extract(fields, '$.create') IS NOT NULL AND change_id IS NOT NULL)
            OR edited_since_sent,
        change_id = CASE WHEN json_extract(fields, '$.create') IS NOT NULL THEN change_id END;
END;

CREATE TRIGGER notebooks_outbox_name AFTER UPDATE OF name ON notebooks
WHEN NOT EXISTS (SELECT 1 FROM sync_state WHERE key = 'applying')
    AND new.name IS NOT old.name
BEGIN
    INSERT INTO outbox (entity, entity_id, fields, base_rev, queued_at)
    VALUES ('notebook', new.id, '{"name":1}', new.rev, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    ON CONFLICT (entity, entity_id)
    DO UPDATE SET fields = json_patch(fields, '{"name":1}'),
        edited_since_sent = (json_extract(fields, '$.create') IS NOT NULL AND change_id IS NOT NULL)
            OR edited_since_sent,
        change_id = CASE WHEN json_extract(fields, '$.create') IS NOT NULL THEN change_id END;
END;

CREATE TRIGGER notebooks_outbox_position AFTER UPDATE OF position ON notebooks
WHEN NOT EXISTS (SELECT 1 FROM sync_state WHERE key = 'applying')
    AND new.position IS NOT old.position
BEGIN
    INSERT INTO outbox (entity, entity_id, fields, base_rev, queued_at)
    VALUES ('notebook', new.id, '{"position":1}', new.rev, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    ON CONFLICT (entity, entity_id)
    DO UPDATE SET fields = json_patch(fields, '{"position":1}'),
        edited_since_sent = (json_extract(fields, '$.create') IS NOT NULL AND change_id IS NOT NULL)
            OR edited_since_sent,
        change_id = CASE WHEN json_extract(fields, '$.create') IS NOT NULL THEN change_id END;
END;

CREATE TRIGGER notebooks_outbox_color AFTER UPDATE OF color ON notebooks
WHEN NOT EXISTS (SELECT 1 FROM sync_state WHERE key = 'applying')
    AND new.color IS NOT old.color
BEGIN
    INSERT INTO outbox (entity, entity_id, fields, base_rev, queued_at)
    VALUES ('notebook', new.id, '{"color":1}', new.rev, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    ON CONFLICT (entity, entity_id)
    DO UPDATE SET fields = json_patch(fields, '{"color":1}'),
        edited_since_sent = (json_extract(fields, '$.create') IS NOT NULL AND change_id IS NOT NULL)
            OR edited_since_sent,
        change_id = CASE WHEN json_extract(fields, '$.create') IS NOT NULL THEN change_id END;
END;

CREATE TRIGGER notebooks_outbox_lifecycle AFTER UPDATE OF deleted_at ON notebooks
WHEN NOT EXISTS (SELECT 1 FROM sync_state WHERE key = 'applying')
    AND new.deleted_at IS NOT old.deleted_at
BEGIN
    INSERT INTO outbox (entity, entity_id, fields, base_rev, queued_at)
    VALUES ('notebook', new.id, '{"lifecycle":1}', new.rev, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
    ON CONFLICT (entity, entity_id)
    DO UPDATE SET fields = json_patch(fields, '{"lifecycle":1}'),
        edited_since_sent = (json_extract(fields, '$.create') IS NOT NULL AND change_id IS NOT NULL)
            OR edited_since_sent,
        change_id = CASE WHEN json_extract(fields, '$.create') IS NOT NULL THEN change_id END;
END;

-- Rows made before sync existed have never been sent: queue them as new,
-- notebooks first.
INSERT INTO outbox (entity, entity_id, fields, base_rev, queued_at)
SELECT 'notebook', id, '{"create":1}', NULL, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
FROM notebooks
WHERE rev IS NULL
    AND NOT EXISTS (SELECT 1 FROM outbox o WHERE o.entity = 'notebook' AND o.entity_id = notebooks.id);

INSERT INTO outbox (entity, entity_id, fields, base_rev, queued_at)
SELECT 'note', id, '{"create":1}', NULL, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
FROM notes
WHERE rev IS NULL
    AND NOT EXISTS (SELECT 1 FROM outbox o WHERE o.entity = 'note' AND o.entity_id = notes.id);
