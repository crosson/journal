//! Writing a journal's view into the index, and searching it.

use journal_core::Id;
use journal_core::journal::{JournalView, Status};
use rusqlite::{Transaction, params};

use super::Index;
use crate::error::StoreError;

const TABLES: [&str; 6] = [
    "topics", "posts", "comments", "members", "mod_log", "search",
];

impl Index {
    /// Replace everything in the index with this view, all at once.
    pub fn fill(&mut self, view: &JournalView) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        for table in TABLES {
            // Table names are fixed above, never from data.
            tx.execute(&format!("DELETE FROM {table}"), [])?;
        }
        fill_topics(&tx, view)?;
        fill_posts(&tx, view)?;
        fill_comments(&tx, view)?;
        fill_members(&tx, view)?;
        fill_mod_log(&tx, view)?;
        tx.commit()?;
        Ok(())
    }

    /// Posts and comments whose words hold this text, as a plain phrase.
    pub fn search(&self, text: &str) -> Result<Vec<Id>, StoreError> {
        let mut query = self
            .conn
            .prepare("SELECT id FROM search WHERE search MATCH ?1 ORDER BY id")?;
        let rows = query.query_map([as_phrase(text)], |row| row.get::<_, Vec<u8>>(0))?;
        let mut found = Vec::new();
        for row in rows {
            if let Ok(id) = Id::from_bytes(&row?) {
                found.push(id);
            }
        }
        Ok(found)
    }
}

/// Quote the text so FTS5 reads it as words, never as its query language.
fn as_phrase(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// Claimed times are u64; SQLite stores i64.
fn time(ts: u64) -> i64 {
    i64::try_from(ts).unwrap_or(i64::MAX)
}

fn count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn id(id: &Id) -> Vec<u8> {
    id.to_bytes().to_vec()
}

fn fill_topics(tx: &Transaction, view: &JournalView) -> Result<(), StoreError> {
    let mut insert = tx.prepare("INSERT INTO topics VALUES (?1, ?2, ?3, ?4, ?5)")?;
    for topic in &view.topics {
        insert.execute(params![
            id(&topic.id),
            topic.title,
            topic.description,
            topic.post_rights.name(),
            topic.archived,
        ])?;
    }
    Ok(())
}

fn fill_posts(tx: &Transaction, view: &JournalView) -> Result<(), StoreError> {
    let mut insert =
        tx.prepare("INSERT INTO posts VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)")?;
    let mut search = tx.prepare("INSERT INTO search (id, title, words) VALUES (?1, ?2, ?3)")?;
    for post in &view.posts {
        insert.execute(params![
            id(&post.id),
            id(&post.topic),
            id(&post.author),
            post.title,
            time(post.time),
            time(post.last_activity),
            count(post.comments),
            count(post.stars),
            post.pin,
            post.locked,
            post.status.name(),
        ])?;
        if post.status == Status::Shown {
            search.execute(params![id(&post.id), post.title, post.words])?;
        }
    }
    Ok(())
}

fn fill_comments(tx: &Transaction, view: &JournalView) -> Result<(), StoreError> {
    let mut insert = tx.prepare("INSERT INTO comments VALUES (?1, ?2, ?3, ?4, ?5)")?;
    let mut search = tx.prepare("INSERT INTO search (id, title, words) VALUES (?1, '', ?2)")?;
    for comment in &view.comments {
        insert.execute(params![
            id(&comment.id),
            id(&comment.post),
            id(&comment.author),
            time(comment.time),
            comment.status.name(),
        ])?;
        if comment.status == Status::Shown {
            search.execute(params![id(&comment.id), comment.words])?;
        }
    }
    Ok(())
}

fn fill_members(tx: &Transaction, view: &JournalView) -> Result<(), StoreError> {
    let mut insert = tx.prepare("INSERT INTO members VALUES (?1, ?2, ?3)")?;
    for member in &view.members {
        let role = member.role.map_or("member", |role| role.name());
        insert.execute(params![id(&member.identity), role, member.probation])?;
    }
    Ok(())
}

fn fill_mod_log(tx: &Transaction, view: &JournalView) -> Result<(), StoreError> {
    let mut insert = tx.prepare("INSERT INTO mod_log VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
    for action in &view.mod_log {
        insert.execute(params![
            id(&action.id),
            id(&action.who),
            action.action,
            action.target.as_ref().map(id),
            action.reason.map(|reason| reason.name()),
            time(action.time),
        ])?;
    }
    Ok(())
}
