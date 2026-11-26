//! The SQLite index: a disposable cache for fast lookups and search
//! (SPEC §2, §15.3). It can always be rebuilt from the journal.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use rusqlite::config::DbConfig;
use rusqlite::{Connection, OpenFlags};

use crate::error::StoreError;

mod fill;
mod query;

pub use query::{CommentRow, Page, PostOrder, PostRow, TopicRow};
pub use search::{MATCH_END, MATCH_START, SearchOrder, SearchRow};
pub use stats::Activity;
mod rows;
mod schema;
mod search;
mod stats;

#[derive(Debug)]
pub struct Index {
    conn: Connection,
}

impl Index {
    /// Make a fresh index at `path`. Any old file there is deleted first, so
    /// we never read a database file we didn't just write (SPEC §15.3).
    pub fn create(path: &Path) -> Result<Index, StoreError> {
        remove_old_files(path)?;
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let conn = Connection::open_with_flags(path, flags)?;
        harden(&conn)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.execute_batch(schema::TABLES)?;
        Ok(Index { conn })
    }

    /// For tests and the fill code: the open connection.
    pub fn connection(&self) -> &Connection {
        &self.conn
    }
}

/// Turn off SQLite features we never use, so a bug elsewhere can't use them.
fn harden(conn: &Connection) -> Result<(), StoreError> {
    let off = [
        DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA,
        DbConfig::SQLITE_DBCONFIG_WRITABLE_SCHEMA,
        DbConfig::SQLITE_DBCONFIG_DQS_DML,
        DbConfig::SQLITE_DBCONFIG_DQS_DDL,
        DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER,
        DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW,
        DbConfig::SQLITE_DBCONFIG_ENABLE_ATTACH_CREATE,
        DbConfig::SQLITE_DBCONFIG_ENABLE_ATTACH_WRITE,
    ];
    for setting in off {
        conn.set_db_config(setting, false)?;
    }
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    Ok(())
}

/// Delete the index file and its WAL side files, if they are there.
fn remove_old_files(path: &Path) -> Result<(), StoreError> {
    let mut names = vec![path.to_path_buf()];
    for suffix in ["-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        names.push(name.into());
    }
    for name in names {
        match fs::remove_file(&name) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}
