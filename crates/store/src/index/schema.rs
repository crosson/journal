/// The index tables. IDs are the 33-byte entry and identity IDs.
/// `status` is one of: shown, held, hidden, pruned, deleted.
pub const TABLES: &str = "
CREATE TABLE topics (
    id BLOB PRIMARY KEY,
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    post_rights TEXT NOT NULL,
    archived INTEGER NOT NULL,
    ord INTEGER NOT NULL
) STRICT;

CREATE TABLE posts (
    id BLOB PRIMARY KEY,
    topic BLOB NOT NULL,
    author BLOB NOT NULL,
    title TEXT NOT NULL,
    time INTEGER NOT NULL,
    last_activity INTEGER NOT NULL,
    comments INTEGER NOT NULL,
    stars INTEGER NOT NULL,
    pin INTEGER,
    locked INTEGER NOT NULL,
    status TEXT NOT NULL
) STRICT;
CREATE INDEX posts_by_topic ON posts (topic, last_activity);

CREATE TABLE comments (
    id BLOB PRIMARY KEY,
    post BLOB NOT NULL,
    author BLOB NOT NULL,
    time INTEGER NOT NULL,
    status TEXT NOT NULL
) STRICT;
CREATE INDEX comments_by_post ON comments (post, time);

CREATE TABLE members (
    identity BLOB PRIMARY KEY,
    role TEXT NOT NULL,
    probation INTEGER NOT NULL
) STRICT;

CREATE TABLE mod_log (
    id BLOB PRIMARY KEY,
    who BLOB NOT NULL,
    action TEXT NOT NULL,
    target BLOB,
    reason TEXT,
    time INTEGER NOT NULL
) STRICT;

-- Search rows are found by number, so one can be removed without a scan.
CREATE TABLE search_ids (
    row INTEGER PRIMARY KEY,
    id BLOB NOT NULL UNIQUE
) STRICT;
CREATE VIRTUAL TABLE search USING fts5 (title, words);
";
