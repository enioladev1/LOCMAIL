-- LOC MAIL initial schema.
--
-- Conventions
--   * Every entity is identified by a UUID stored as a 16-byte BLOB.
--   * Timestamps are UTC milliseconds since the Unix epoch.
--   * STRICT tables make SQLite reject values of the wrong type.
--   * Retention is expressed in days; 0 means "never expire".

CREATE TABLE projects (
    id          BLOB    PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    name        TEXT    NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
    description TEXT    NOT NULL DEFAULT '' CHECK (length(description) <= 500),
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
) STRICT;

CREATE UNIQUE INDEX projects_name_unique ON projects (name COLLATE NOCASE);

CREATE TABLE project_settings (
    id             BLOB    PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    project_id     BLOB    NOT NULL UNIQUE REFERENCES projects (id) ON DELETE CASCADE,
    smtp_enabled   INTEGER NOT NULL DEFAULT 1 CHECK (smtp_enabled IN (0, 1)),
    -- NULL inherits the global retention period.
    retention_days INTEGER CHECK (retention_days IS NULL OR retention_days IN (0, 1, 3, 7, 14, 30)),
    updated_at     INTEGER NOT NULL
) STRICT;

-- One active credential per project. Rotation replaces the row, which revokes
-- the previous username and password immediately. Logins are checked against a
-- SHA-256 digest: passwords carry ~190 bits of entropy, so a slow password hash
-- would add cost without adding security.
CREATE TABLE smtp_credentials (
    id            BLOB    PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    project_id    BLOB    NOT NULL UNIQUE REFERENCES projects (id) ON DELETE CASCADE,
    username      TEXT    NOT NULL UNIQUE CHECK (length(username) BETWEEN 1 AND 128),
    password_hash BLOB    NOT NULL CHECK (length(password_hash) = 32),
    -- Encrypted copy, so that the dashboard can show the password.
    password_sealed BLOB  NOT NULL,
    created_at    INTEGER NOT NULL,
    last_used_at  INTEGER
) STRICT;

CREATE TABLE emails (
    id               BLOB    PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    project_id       BLOB    NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    message_id       TEXT,
    subject          TEXT    NOT NULL DEFAULT '',
    from_name        TEXT,
    from_address     TEXT    NOT NULL DEFAULT '',
    envelope_from    TEXT    NOT NULL DEFAULT '',
    -- Denormalised so that listing the inbox needs no joins and no bodies.
    to_summary       TEXT    NOT NULL DEFAULT '',
    preview          TEXT    NOT NULL DEFAULT '',
    sent_at          INTEGER,
    received_at      INTEGER NOT NULL,
    raw_size         INTEGER NOT NULL CHECK (raw_size >= 0),
    attachment_count INTEGER NOT NULL DEFAULT 0 CHECK (attachment_count >= 0),
    attachment_size  INTEGER NOT NULL DEFAULT 0 CHECK (attachment_size >= 0),
    has_html         INTEGER NOT NULL DEFAULT 0 CHECK (has_html IN (0, 1)),
    has_text         INTEGER NOT NULL DEFAULT 0 CHECK (has_text IN (0, 1)),
    is_read          INTEGER NOT NULL DEFAULT 0 CHECK (is_read IN (0, 1)),
    -- 'strip_pending' marks messages whose attachment bytes still have to be
    -- removed from the raw source; the job is resumed after a crash.
    raw_state        TEXT    NOT NULL DEFAULT 'full'
                             CHECK (raw_state IN ('full', 'strip_pending', 'stripped'))
) STRICT;

CREATE INDEX emails_received ON emails (received_at DESC, id DESC);
CREATE INDEX emails_project_received ON emails (project_id, received_at DESC, id DESC);
CREATE INDEX emails_from ON emails (from_address COLLATE NOCASE, received_at DESC);
CREATE INDEX emails_subject ON emails (subject COLLATE NOCASE, received_at DESC);
CREATE INDEX emails_size ON emails (raw_size);
-- Covers the per-project storage aggregates.
CREATE INDEX emails_project_usage
    ON emails (project_id, raw_size, attachment_count, attachment_size, is_read);
CREATE INDEX emails_strip_pending ON emails (raw_state) WHERE raw_state = 'strip_pending';

CREATE TABLE email_recipients (
    id          BLOB    PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    email_id    BLOB    NOT NULL REFERENCES emails (id) ON DELETE CASCADE,
    kind        TEXT    NOT NULL CHECK (kind IN ('to', 'cc', 'bcc')),
    address     TEXT    NOT NULL,
    name        TEXT,
    -- Whether the address was also an SMTP envelope recipient (RCPT TO).
    in_envelope INTEGER NOT NULL CHECK (in_envelope IN (0, 1)),
    position    INTEGER NOT NULL
) STRICT;

CREATE INDEX email_recipients_email ON email_recipients (email_id, position);
CREATE INDEX email_recipients_address ON email_recipients (address COLLATE NOCASE);

CREATE TABLE email_attachments (
    id           BLOB    PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    email_id     BLOB    NOT NULL REFERENCES emails (id) ON DELETE CASCADE,
    -- Sanitised display name. The file on disk is named by `id`, never by this.
    filename     TEXT    NOT NULL,
    content_type TEXT    NOT NULL,
    content_id   TEXT,
    is_inline    INTEGER NOT NULL CHECK (is_inline IN (0, 1)),
    size         INTEGER NOT NULL CHECK (size >= 0),
    position     INTEGER NOT NULL
) STRICT;

CREATE INDEX email_attachments_email ON email_attachments (email_id, position);

-- Full-text search. FTS5 addresses rows by integer rowid, so this table maps
-- each email UUID to a stable internal rowid that is never exposed.
CREATE TABLE email_search_map (
    doc_id   INTEGER PRIMARY KEY,
    email_id BLOB    NOT NULL UNIQUE REFERENCES emails (id) ON DELETE CASCADE
) STRICT;

CREATE VIRTUAL TABLE email_search USING fts5 (
    subject, sender, recipients, body,
    tokenize = 'unicode61 remove_diacritics 2',
    prefix = '2 3'
);

CREATE TRIGGER email_search_map_delete AFTER DELETE ON email_search_map
BEGIN
    DELETE FROM email_search WHERE rowid = old.doc_id;
END;

-- Hourly receive counters. They survive retention so activity history stays
-- meaningful after the messages themselves have expired.
CREATE TABLE activity_hourly (
    id             BLOB    PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    project_id     BLOB    NOT NULL REFERENCES projects (id) ON DELETE CASCADE,
    hour_start     INTEGER NOT NULL,
    received_count INTEGER NOT NULL CHECK (received_count >= 0),
    received_bytes INTEGER NOT NULL CHECK (received_bytes >= 0),
    UNIQUE (project_id, hour_start)
) STRICT;

CREATE INDEX activity_hourly_time ON activity_hourly (hour_start);

-- Files to remove after the transaction that orphaned them has committed.
CREATE TABLE pending_file_deletions (
    id            BLOB    PRIMARY KEY NOT NULL CHECK (length(id) = 16),
    relative_path TEXT    NOT NULL,
    created_at    INTEGER NOT NULL
) STRICT;

CREATE TABLE application_settings (
    id             BLOB    PRIMARY KEY NOT NULL
                           CHECK (id = x'00000000000070008000000000000001'),
    retention_days INTEGER NOT NULL DEFAULT 7 CHECK (retention_days IN (0, 1, 3, 7, 14, 30)),
    updated_at     INTEGER NOT NULL
) STRICT;

INSERT INTO application_settings (id, retention_days, updated_at)
VALUES (x'00000000000070008000000000000001', 7, 0);

CREATE TABLE notification_settings (
    id              BLOB    PRIMARY KEY NOT NULL
                            CHECK (id = x'00000000000070008000000000000002'),
    desktop_enabled INTEGER NOT NULL DEFAULT 1 CHECK (desktop_enabled IN (0, 1)),
    sound_enabled   INTEGER NOT NULL DEFAULT 1 CHECK (sound_enabled IN (0, 1)),
    show_sender     INTEGER NOT NULL DEFAULT 1 CHECK (show_sender IN (0, 1)),
    show_subject    INTEGER NOT NULL DEFAULT 1 CHECK (show_subject IN (0, 1)),
    -- Off by default: previews can put message contents on a lock screen.
    show_preview    INTEGER NOT NULL DEFAULT 0 CHECK (show_preview IN (0, 1)),
    updated_at      INTEGER NOT NULL
) STRICT;

INSERT INTO notification_settings (id, updated_at)
VALUES (x'00000000000070008000000000000002', 0);
