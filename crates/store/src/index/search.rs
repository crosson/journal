//! Searching shown posts and comments (SPEC §2: FTS5 search). Only shown
//! words are in the search table, so hidden or removed ones never turn up.
//! Replies go out of sight with a hidden or pruned post, but not with a
//! deleted one: an author can't bury replies (SPEC §9.5, §9.6).

use journal_core::Id;
use rusqlite::params;

use super::Index;
use super::query::Page;
use crate::error::StoreError;

/// Marks around matched words in a snippet. Text in a journal can't hold
/// control characters (SPEC §8), so these never come from the words.
pub const MATCH_START: char = '\u{2}';
pub const MATCH_END: char = '\u{3}';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchOrder {
    /// Best matches first; a match in a title counts double.
    Best,
    Newest,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchRow {
    pub id: Id,
    /// A few words of the post or comment around the match (never the
    /// title, which shows anyway), with matches between `MATCH_START` and
    /// `MATCH_END`.
    pub snippet: String,
}

impl Index {
    /// Posts and comments holding every word of `text`, in any order. The
    /// last word may be the start of a word, for searching as you type.
    /// `now` caps claimed times for the newest-first order (SPEC §11).
    pub fn search_rows(
        &self,
        text: &str,
        order: SearchOrder,
        now: u64,
        page: Page,
    ) -> Result<Vec<SearchRow>, StoreError> {
        let Some(wanted) = as_query(text) else {
            return Ok(Vec::new());
        };
        // Each ORDER BY is fixed text chosen here, never built from data.
        let order_by = match order {
            SearchOrder::Best => "bm25(search, 2.0, 1.0), search_ids.id",
            SearchOrder::Newest => {
                "MIN(COALESCE(posts.time, comments.time, 0), ?2) DESC, search_ids.id"
            }
        };
        let sql = format!(
            "SELECT search_ids.id, snippet(search, 1, char(2), char(3), '…', 16) \
             FROM search JOIN search_ids ON search_ids.row = search.rowid \
             LEFT JOIN posts ON posts.id = search_ids.id \
             LEFT JOIN comments ON comments.id = search_ids.id \
             LEFT JOIN posts AS parent ON parent.id = comments.post \
             WHERE search MATCH ?1 \
             AND (comments.id IS NULL OR parent.status NOT IN ('hidden', 'pruned')) \
             ORDER BY {order_by} LIMIT ?3 OFFSET ?4"
        );
        let mut query = self.conn.prepare(&sql)?;
        let rows = query.query_map(
            params![wanted, as_i64(now), as_i64(page.count), as_i64(page.skip)],
            |row| Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, String>(1)?)),
        )?;
        let mut found = Vec::new();
        for row in rows {
            let (id, snippet) = row?;
            if let Ok(id) = Id::from_bytes(&id) {
                found.push(SearchRow { id, snippet });
            }
        }
        Ok(found)
    }

    /// Every match for `text`, best first.
    pub fn search(&self, text: &str) -> Result<Vec<Id>, StoreError> {
        let all = Page {
            skip: 0,
            count: usize::MAX >> 1,
        };
        let rows = self.search_rows(text, SearchOrder::Best, u64::MAX, all)?;
        Ok(rows.into_iter().map(|row| row.id).collect())
    }
}

/// Each word quoted, so FTS5 reads it as a word, never as its query
/// language; the last one may be the start of a word. None if no words.
fn as_query(text: &str) -> Option<String> {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|word| format!("\"{}\"", word.replace('"', "\"\"")))
        .collect();
    let (last, rest) = words.split_last()?;
    let mut query = rest.join(" ");
    if !query.is_empty() {
        query.push(' ');
    }
    query.push_str(last);
    query.push('*');
    Some(query)
}

fn as_i64(n: impl TryInto<i64>) -> i64 {
    n.try_into().unwrap_or(i64::MAX)
}
