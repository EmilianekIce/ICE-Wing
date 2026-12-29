CREATE TABLE IF NOT EXISTS reports (
    id INTEGER PRIMARY KEY,
    title TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 120),
    description TEXT NOT NULL CHECK (length(description) BETWEEN 1 AND 3000),
    createdAt TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    fingerprint BLOB NOT NULL UNIQUE
);

-- Separate from the public reports. Only a short-lived, keyed tag is stored.
CREATE TABLE IF NOT EXISTS cooldowns (
    tag BLOB PRIMARY KEY,
    expires INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS cooldown_expiry ON cooldowns(expires);
CREATE TABLE IF NOT EXISTS settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    secret TEXT NOT NULL
);
INSERT OR IGNORE INTO settings VALUES (1, hex(randomblob(32)));

-- Additive upgrade. Existing reports without a row are open and unanswered.
CREATE TABLE IF NOT EXISTS report_updates (
    report_id INTEGER PRIMARY KEY REFERENCES reports(id),
    reply TEXT NOT NULL CHECK (length(reply) <= 3000),
    fixed INTEGER NOT NULL CHECK (fixed IN (0, 1)),
    revision INTEGER NOT NULL CHECK (revision > 0)
);

-- No row means editing is disabled. Never store the bookmark itself here.
CREATE TABLE IF NOT EXISTS editor_access (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    digest BLOB NOT NULL CHECK (length(digest) = 32)
);
