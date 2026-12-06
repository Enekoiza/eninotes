-- The UTF-8 size of a note's title and body, so that a pull can size a page
-- without reading the bodies. Generated, so a release that does not know the
-- column (after a rollback) still keeps it right; existing rows are filled in
-- by the ALTER itself.
ALTER TABLE notes
    ADD COLUMN text_bytes BIGINT
        GENERATED ALWAYS AS (OCTET_LENGTH(title) + OCTET_LENGTH(body)) STORED NOT NULL;
