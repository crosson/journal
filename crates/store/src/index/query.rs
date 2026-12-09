//! Reading lists back out of the index, sorted and in pages (SPEC §5.2).

use journal_core::Id;
use journal_core::journal::Status;
use rusqlite::{OptionalExtension, Row, params};

use super::Index;
use crate::error::StoreError;

/// How to sort a topic's posts. Pinned posts are listed apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostOrder {
    LatestActivity,
    Newest,
    /// Posts made at or after `since`, most stars first.
    MostStars {
        since: u64,
    },
    MostComments,
}

/// Which slice of a long list to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    pub skip: usize,
    pub count: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CommentOrder {
    #[default]
    OldestFirst,
    NewestFirst,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopicRow {
    pub id: Id,
    pub title: String,
    pub description: String,
    pub post_rights: String,
    pub archived: bool,
    pub order: u16,
}

/// A post as listed. Times are claimed, never trusted (SPEC §11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostRow {
    pub id: Id,
    pub topic: Id,
    pub author: Id,
    pub title: String,
    pub time: u64,
    pub last_activity: u64,
    pub comments: usize,
    pub stars: usize,
    pub pin: Option<u16>,
    pub locked: bool,
    pub status: Status,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentRow {
    pub id: Id,
    pub post: Id,
    pub author: Id,
    pub time: u64,
    pub status: Status,
}

const POST_COLUMNS: &str =
    "id, topic, author, title, time, last_activity, comments, stars, pin, locked, status";

impl Index {
    /// Every topic, in the journal's order, then by title.
    pub fn topic_rows(&self) -> Result<Vec<TopicRow>, StoreError> {
        let mut query = self.conn.prepare(
            "SELECT id, title, description, post_rights, archived, ord FROM topics \
             ORDER BY ord, title, id",
        )?;
        let rows = query.query_map([], |row| {
            Ok((
                row.get::<_, Vec<u8>>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, bool>(4)?,
                row.get::<_, u16>(5)?,
            ))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (id, title, description, post_rights, archived, order) = row?;
            if let Ok(id) = Id::from_bytes(&id) {
                found.push(TopicRow {
                    id,
                    title,
                    description,
                    post_rights,
                    archived,
                    order,
                });
            }
        }
        Ok(found)
    }

    /// Pinned posts, by pin position, lower ID first on a tie (SPEC §6.2).
    /// `topic` None means every topic. Deleted posts drop out.
    pub fn pinned_rows(&self, topic: Option<&Id>) -> Result<Vec<PostRow>, StoreError> {
        let sql = format!(
            "SELECT {POST_COLUMNS} FROM posts WHERE pin IS NOT NULL AND status != 'deleted' \
             AND (?1 IS NULL OR topic = ?1) ORDER BY pin, id"
        );
        let mut query = self.conn.prepare(&sql)?;
        let rows = query.query_map(params![topic.map(id_bytes)], read_post)?;
        collect(rows)
    }

    /// Posts that are not pinned, sorted and paged. `now` caps claimed
    /// times, so a future time gets no boost (SPEC §11).
    pub fn post_rows(
        &self,
        topic: Option<&Id>,
        order: PostOrder,
        now: u64,
        page: Page,
    ) -> Result<Vec<PostRow>, StoreError> {
        // Each ORDER BY is fixed text chosen here, never built from data.
        let (since, order_by) = match order {
            PostOrder::LatestActivity => (0, "MIN(last_activity, ?2) DESC, id"),
            PostOrder::Newest => (0, "MIN(time, ?2) DESC, id"),
            PostOrder::MostStars { since } => {
                (since, "stars DESC, MIN(last_activity, ?2) DESC, id")
            }
            PostOrder::MostComments => (0, "comments DESC, MIN(last_activity, ?2) DESC, id"),
        };
        let sql = format!(
            "SELECT {POST_COLUMNS} FROM posts WHERE pin IS NULL AND status != 'deleted' \
             AND (?1 IS NULL OR topic = ?1) AND MIN(time, ?2) >= ?3 \
             ORDER BY {order_by} LIMIT ?4 OFFSET ?5"
        );
        let mut query = self.conn.prepare(&sql)?;
        let rows = query.query_map(
            params![
                topic.map(id_bytes),
                as_i64(now),
                as_i64(since),
                as_i64(page.count),
                as_i64(page.skip),
            ],
            read_post,
        )?;
        collect(rows)
    }

    /// How many comments come before this one on its post, in the order
    /// `comment_rows` gives. None if it isn't a comment on that post.
    pub fn comment_place(
        &self,
        post: &Id,
        comment: &Id,
        now: u64,
    ) -> Result<Option<usize>, StoreError> {
        let mut query = self.conn.prepare(
            "SELECT (SELECT COUNT(*) FROM comments AS other WHERE other.post = ?1 \
             AND (MIN(other.time, ?3), other.id) < (MIN(mine.time, ?3), mine.id)) \
             FROM comments AS mine WHERE mine.id = ?2 AND mine.post = ?1",
        )?;
        let params = params![id_bytes(post), id_bytes(comment), as_i64(now)];
        let place: Option<i64> = query.query_row(params, |row| row.get(0)).optional()?;
        Ok(place.and_then(|n| usize::try_from(n).ok()))
    }

    /// One person's posts, newest first, pinned or not. Deleted posts drop
    /// out. Times are capped at `now`.
    pub fn author_post_rows(
        &self,
        author: &Id,
        now: u64,
        page: Page,
    ) -> Result<Vec<PostRow>, StoreError> {
        let sql = format!(
            "SELECT {POST_COLUMNS} FROM posts WHERE author = ?1 AND status != 'deleted' \
             ORDER BY MIN(time, ?2) DESC, id LIMIT ?3 OFFSET ?4"
        );
        let mut query = self.conn.prepare(&sql)?;
        let rows = query.query_map(
            params![
                id_bytes(author),
                as_i64(now),
                as_i64(page.count),
                as_i64(page.skip)
            ],
            read_post,
        )?;
        collect(rows)
    }

    /// One post's row, if the index has it.
    pub fn post_row(&self, post: &Id) -> Result<Option<PostRow>, StoreError> {
        let sql = format!("SELECT {POST_COLUMNS} FROM posts WHERE id = ?1");
        let mut query = self.conn.prepare(&sql)?;
        let rows = query.query_map([id_bytes(post)], read_post)?;
        Ok(collect(rows)?.into_iter().next())
    }

    /// A post's comments, oldest first, paged. Times are capped at `now`.
    pub fn comment_rows(
        &self,
        post: &Id,
        now: u64,
        page: Page,
    ) -> Result<Vec<CommentRow>, StoreError> {
        self.comment_rows_order(post, now, page, CommentOrder::OldestFirst)
    }

    /// A post's comments in the chosen direction, paged.
    pub fn comment_rows_order(
        &self,
        post: &Id,
        now: u64,
        page: Page,
        order: CommentOrder,
    ) -> Result<Vec<CommentRow>, StoreError> {
        let direction = match order {
            CommentOrder::OldestFirst => "ASC",
            CommentOrder::NewestFirst => "DESC",
        };
        let sql = format!(
            "SELECT id, post, author, time, status FROM comments WHERE post = ?1 ORDER BY MIN(time, ?2) {direction}, id {direction} LIMIT ?3 OFFSET ?4"
        );
        let mut query = self.conn.prepare(&sql)?;
        let rows = query.query_map(
            params![
                id_bytes(post),
                as_i64(now),
                as_i64(page.count),
                as_i64(page.skip)
            ],
            |row| {
                Ok((
                    row.get::<_, Vec<u8>>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, String>(4)?,
                ))
            },
        )?;
        let mut found = Vec::new();
        for row in rows {
            let (id, post, author, time, status) = row?;
            let (Ok(id), Ok(post), Ok(author), Some(status)) = (
                Id::from_bytes(&id),
                Id::from_bytes(&post),
                Id::from_bytes(&author),
                status_from_name(&status),
            ) else {
                continue;
            };
            found.push(CommentRow {
                id,
                post,
                author,
                time: as_u64(time),
                status,
            });
        }
        Ok(found)
    }
}

impl Index {
    /// The latest mod action of this kind on `target`, like "mod.hide":
    /// who did it, and the reason's name. Shown in place of the words.
    pub fn latest_mod_action(
        &self,
        target: &Id,
        action: &str,
    ) -> Result<Option<(Id, Option<String>)>, StoreError> {
        let mut query = self.conn.prepare(
            "SELECT who, reason FROM mod_log WHERE target = ?1 AND action = ?2 \
             ORDER BY time DESC, id LIMIT 1",
        )?;
        let mut rows = query.query_map(params![id_bytes(target), action], |row| {
            Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Option<String>>(1)?))
        })?;
        match rows.next() {
            Some(row) => {
                let (who, reason) = row?;
                Ok(Id::from_bytes(&who).ok().map(|who| (who, reason)))
            }
            None => Ok(None),
        }
    }
}

/// The raw columns of one post row, checked into a `PostRow` later.
type RawPost = (
    Vec<u8>,
    Vec<u8>,
    Vec<u8>,
    String,
    [i64; 4],
    Option<u16>,
    bool,
    String,
);

fn read_post(row: &Row<'_>) -> rusqlite::Result<RawPost> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        [row.get(4)?, row.get(5)?, row.get(6)?, row.get(7)?],
        row.get(8)?,
        row.get(9)?,
        row.get(10)?,
    ))
}

fn collect(
    rows: impl Iterator<Item = rusqlite::Result<RawPost>>,
) -> Result<Vec<PostRow>, StoreError> {
    let mut found = Vec::new();
    for row in rows {
        if let Some(post) = to_post_row(row?) {
            found.push(post);
        }
    }
    Ok(found)
}

/// None if a column is damaged; the row is then skipped.
fn to_post_row(raw: RawPost) -> Option<PostRow> {
    let (id, topic, author, title, [time, last, comments, stars], pin, locked, status) = raw;
    Some(PostRow {
        id: Id::from_bytes(&id).ok()?,
        topic: Id::from_bytes(&topic).ok()?,
        author: Id::from_bytes(&author).ok()?,
        title,
        time: as_u64(time),
        last_activity: as_u64(last),
        comments: usize::try_from(comments).ok()?,
        stars: usize::try_from(stars).ok()?,
        pin,
        locked,
        status: status_from_name(&status)?,
    })
}

fn status_from_name(name: &str) -> Option<Status> {
    [
        Status::Shown,
        Status::Held,
        Status::Hidden,
        Status::Pruned,
        Status::Deleted,
    ]
    .into_iter()
    .find(|status| status.name() == name)
}

fn id_bytes(id: &Id) -> Vec<u8> {
    id.to_bytes().to_vec()
}

pub(super) fn as_i64(n: impl TryInto<i64>) -> i64 {
    n.try_into().unwrap_or(i64::MAX)
}

pub(super) fn as_u64(n: i64) -> u64 {
    u64::try_from(n).unwrap_or(0)
}
