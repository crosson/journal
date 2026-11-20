//! Writing a journal's view into the index, and searching it.

use journal_core::Id;
use journal_core::journal::{JournalView, Touched, Viewer};

use super::Index;
use super::rows::Rows;
use crate::error::StoreError;

const TABLES: [&str; 7] = [
    "topics",
    "posts",
    "comments",
    "members",
    "mod_log",
    "search_ids",
    "search",
];

impl Index {
    /// Replace everything in the index with this view, all at once.
    pub fn fill(&mut self, view: &JournalView) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        for table in TABLES {
            // Table names are fixed above, never from data.
            tx.execute(&format!("DELETE FROM {table}"), [])?;
        }
        let mut rows = Rows::new(&tx)?;
        for topic in &view.topics {
            rows.put_topic(topic)?;
        }
        for post in &view.posts {
            rows.put_post(post)?;
        }
        for comment in &view.comments {
            rows.put_comment(comment)?;
        }
        for member in &view.members {
            rows.put_member(member)?;
        }
        for action in &view.mod_log {
            rows.put_mod_action(action)?;
        }
        drop(rows);
        tx.commit()?;
        Ok(())
    }

    /// Redo only the touched rows, all at once; or everything, if that's
    /// what was touched.
    pub fn update(&mut self, viewer: &Viewer, touched: &Touched) -> Result<(), StoreError> {
        let (entries, members, topics) = match touched {
            Touched::Everything => return self.fill(&viewer.view()),
            Touched::Rows {
                entries,
                members,
                topics,
            } => (entries, members, topics),
        };
        let tx = self.conn.transaction()?;
        let mut rows = Rows::new(&tx)?;
        for entry in entries {
            rows.remove_entry(entry)?;
            if let Some(post) = viewer.post(entry) {
                rows.put_post(&post)?;
            }
            if let Some(comment) = viewer.comment(entry) {
                rows.put_comment(&comment)?;
            }
            if let Some(action) = viewer.mod_action(entry) {
                rows.put_mod_action(&action)?;
            }
        }
        for identity in members {
            rows.remove_member(identity)?;
            if let Some(member) = viewer.member(identity) {
                rows.put_member(&member)?;
            }
        }
        for topic in topics {
            rows.remove_topic(topic)?;
            if let Some(row) = viewer.topic(topic) {
                rows.put_topic(&row)?;
            }
        }
        drop(rows);
        tx.commit()?;
        Ok(())
    }

    /// Posts and comments whose words hold this text, as a plain phrase.
    pub fn search(&self, text: &str) -> Result<Vec<Id>, StoreError> {
        let mut query = self.conn.prepare(
            "SELECT search_ids.id FROM search JOIN search_ids ON search_ids.row = search.rowid \
             WHERE search MATCH ?1 ORDER BY search_ids.id",
        )?;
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
