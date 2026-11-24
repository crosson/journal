//! Topics, and the Classic forum template (SPEC §6.8).

use journal_core::Id;
use journal_core::journal::PostRights;

use crate::error::CliError;
use journal_daemon::journals::OpenJournal;
use journal_daemon::topics;

/// A topic as listed.
pub struct TopicRow {
    pub id: Id,
    pub title: String,
    pub post_rights: String,
    pub archived: bool,
}

pub fn create_topic(
    open: &mut OpenJournal,
    title: &str,
    description: &str,
    rights: PostRights,
) -> Result<Id, CliError> {
    Ok(topics::create_topic(
        &mut open.writer(),
        title,
        description,
        rights,
    )?)
}

/// Topics from the index, in the journal's order.
pub fn list_topics(open: &OpenJournal) -> Result<Vec<TopicRow>, CliError> {
    let conn = open.store.index().connection();
    let mut query = conn
        .prepare("SELECT id, title, post_rights, archived FROM topics ORDER BY ord, title, id")
        .map_err(journal_store::StoreError::from)?;
    let rows = query
        .query_map([], |row| {
            Ok((
                row.get::<_, Vec<u8>>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, bool>(3)?,
            ))
        })
        .map_err(journal_store::StoreError::from)?;
    let mut topics = Vec::new();
    for row in rows {
        let (id, title, post_rights, archived) = row.map_err(journal_store::StoreError::from)?;
        if let Ok(id) = Id::from_bytes(&id) {
            topics.push(TopicRow {
                id,
                title,
                post_rights,
                archived,
            });
        }
    }
    Ok(topics)
}

/// An Admin topic only mods post in, with a pinned, locked Rules post, and
/// a General topic for everyone.
pub fn classic_template(open: &mut OpenJournal) -> Result<(), CliError> {
    Ok(topics::classic_template(&mut open.writer())?)
}
