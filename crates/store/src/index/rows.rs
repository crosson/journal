//! Putting one row in the index, or taking one out.

use journal_core::Id;
use journal_core::journal::{CommentView, MemberView, ModAction, PostView, Status, TopicView};
use rusqlite::{OptionalExtension, Statement, Transaction, params};

use crate::error::StoreError;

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

/// Every statement a change needs, made once per transaction.
pub(super) struct Rows<'t> {
    tx: &'t Transaction<'t>,
    topic: Statement<'t>,
    post: Statement<'t>,
    comment: Statement<'t>,
    member: Statement<'t>,
    mod_action: Statement<'t>,
    search_id: Statement<'t>,
    search: Statement<'t>,
    find_search: Statement<'t>,
    removes: Vec<Statement<'t>>,
    remove_search: Statement<'t>,
    remove_search_id: Statement<'t>,
    remove_member: Statement<'t>,
    remove_topic: Statement<'t>,
}

impl<'t> Rows<'t> {
    pub(super) fn new(tx: &'t Transaction<'t>) -> Result<Rows<'t>, StoreError> {
        let mut removes = Vec::new();
        for table in ["posts", "comments", "mod_log"] {
            // Table names are fixed here, never from data.
            removes.push(tx.prepare(&format!("DELETE FROM {table} WHERE id = ?1"))?);
        }
        Ok(Rows {
            tx,
            topic: tx.prepare("INSERT INTO topics VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?,
            post: tx.prepare(
                "INSERT INTO posts VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?,
            comment: tx.prepare("INSERT INTO comments VALUES (?1, ?2, ?3, ?4, ?5)")?,
            member: tx.prepare("INSERT INTO members VALUES (?1, ?2, ?3)")?,
            mod_action: tx.prepare("INSERT INTO mod_log VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?,
            search_id: tx.prepare("INSERT INTO search_ids (id) VALUES (?1)")?,
            search: tx.prepare("INSERT INTO search (rowid, title, words) VALUES (?1, ?2, ?3)")?,
            find_search: tx.prepare("SELECT row FROM search_ids WHERE id = ?1")?,
            removes,
            remove_search: tx.prepare("DELETE FROM search WHERE rowid = ?1")?,
            remove_search_id: tx.prepare("DELETE FROM search_ids WHERE row = ?1")?,
            remove_member: tx.prepare("DELETE FROM members WHERE identity = ?1")?,
            remove_topic: tx.prepare("DELETE FROM topics WHERE id = ?1")?,
        })
    }

    pub(super) fn put_topic(&mut self, topic: &TopicView) -> Result<(), StoreError> {
        self.topic.execute(params![
            id(&topic.id),
            topic.title,
            topic.description,
            topic.post_rights.name(),
            topic.archived,
            topic.order,
        ])?;
        Ok(())
    }

    pub(super) fn put_post(&mut self, post: &PostView) -> Result<(), StoreError> {
        self.post.execute(params![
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
            self.put_search(&post.id, &post.title, &post.words)?;
        }
        Ok(())
    }

    pub(super) fn put_comment(&mut self, comment: &CommentView) -> Result<(), StoreError> {
        self.comment.execute(params![
            id(&comment.id),
            id(&comment.post),
            id(&comment.author),
            time(comment.time),
            comment.status.name(),
        ])?;
        if comment.status == Status::Shown {
            self.put_search(&comment.id, "", &comment.words)?;
        }
        Ok(())
    }

    pub(super) fn put_member(&mut self, member: &MemberView) -> Result<(), StoreError> {
        let role = member.role.map_or("member", |role| role.name());
        self.member
            .execute(params![id(&member.identity), role, member.probation])?;
        Ok(())
    }

    pub(super) fn put_mod_action(&mut self, action: &ModAction) -> Result<(), StoreError> {
        self.mod_action.execute(params![
            id(&action.id),
            id(&action.who),
            action.action,
            action.target.as_ref().map(id),
            action.reason.map(|reason| reason.name()),
            time(action.time),
        ])?;
        Ok(())
    }

    /// The search row takes the number its ID got in `search_ids`.
    fn put_search(&mut self, entry: &Id, title: &str, words: &str) -> Result<(), StoreError> {
        self.search_id.execute([id(entry)])?;
        let row = self.tx.last_insert_rowid();
        self.search.execute(params![row, title, words])?;
        Ok(())
    }

    /// Take out an entry's post, comment, mod log, and search rows.
    pub(super) fn remove_entry(&mut self, entry: &Id) -> Result<(), StoreError> {
        let key = id(entry);
        for remove in &mut self.removes {
            remove.execute([&key])?;
        }
        let row: Option<i64> = self
            .find_search
            .query_row([&key], |row| row.get(0))
            .optional()?;
        if let Some(row) = row {
            self.remove_search.execute([row])?;
            self.remove_search_id.execute([row])?;
        }
        Ok(())
    }

    pub(super) fn remove_member(&mut self, identity: &Id) -> Result<(), StoreError> {
        self.remove_member.execute([id(identity)])?;
        Ok(())
    }

    pub(super) fn remove_topic(&mut self, topic: &Id) -> Result<(), StoreError> {
        self.remove_topic.execute([id(topic)])?;
        Ok(())
    }
}
