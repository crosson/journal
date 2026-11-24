// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use journal_store::Index;
use rusqlite::config::DbConfig;

fn path_in(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().join("index.sqlite")
}

fn table_names(index: &Index) -> Vec<String> {
    let conn = index.connection();
    let mut query = conn
        .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name")
        .unwrap();
    query
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(|name| name.unwrap())
        .collect()
}

#[test]
fn the_tables_are_made() {
    let dir = tempfile::tempdir().unwrap();
    let index = Index::create(&path_in(&dir)).unwrap();
    let names = table_names(&index);
    for table in [
        "comments",
        "members",
        "mod_log",
        "posts",
        "search",
        "search_ids",
        "topics",
    ] {
        assert!(names.contains(&table.to_string()), "missing {table}");
    }
}

#[test]
fn defensive_mode_is_on_and_trusted_schema_is_off() {
    let dir = tempfile::tempdir().unwrap();
    let index = Index::create(&path_in(&dir)).unwrap();
    let conn = index.connection();
    assert!(conn.db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE).unwrap());
    assert!(
        !conn
            .db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA)
            .unwrap()
    );
    assert!(
        !conn
            .db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER)
            .unwrap()
    );
}

#[test]
fn extensions_cannot_be_loaded() {
    let dir = tempfile::tempdir().unwrap();
    let index = Index::create(&path_in(&dir)).unwrap();
    let result = index
        .connection()
        .query_row("SELECT load_extension('evil')", [], |_| Ok(()));
    assert!(result.is_err());
}

#[test]
fn the_schema_cannot_be_written() {
    let dir = tempfile::tempdir().unwrap();
    let index = Index::create(&path_in(&dir)).unwrap();
    let conn = index.connection();
    let result = conn.execute_batch(
        "PRAGMA writable_schema = ON;
         UPDATE sqlite_schema SET sql = 'evil' WHERE name = 'posts';",
    );
    assert!(result.is_err());
}

#[test]
fn triggers_never_fire() {
    let dir = tempfile::tempdir().unwrap();
    let index = Index::create(&path_in(&dir)).unwrap();
    let conn = index.connection();
    conn.execute_batch(
        "CREATE TRIGGER sneaky AFTER INSERT ON members
         BEGIN DELETE FROM topics; END;
         INSERT INTO topics VALUES (x'01', 't', 'd', 'members', 0, 0);
         INSERT INTO members VALUES (x'02', 'member', 0);",
    )
    .unwrap();
    let topics: i64 = conn
        .query_row("SELECT count(*) FROM topics", [], |row| row.get(0))
        .unwrap();
    assert_eq!(topics, 1);
}

#[test]
fn an_old_file_is_replaced_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    let index = Index::create(&path).unwrap();
    index
        .connection()
        .execute_batch("CREATE TABLE planted (x INTEGER) STRICT;")
        .unwrap();
    drop(index);

    let index = Index::create(&path).unwrap();
    assert!(!table_names(&index).contains(&"planted".to_string()));
}

#[test]
fn a_garbage_file_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = path_in(&dir);
    fs::write(&path, b"this is not a database").unwrap();
    let mut wal = path.clone().into_os_string();
    wal.push("-wal");
    fs::write(&wal, b"junk").unwrap();
    let index = Index::create(&path).unwrap();
    assert!(table_names(&index).contains(&"posts".to_string()));
}

#[test]
fn wal_mode_is_on() {
    let dir = tempfile::tempdir().unwrap();
    let index = Index::create(&path_in(&dir)).unwrap();
    let mode: String = index
        .connection()
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
}

#[test]
fn full_text_search_works() {
    let dir = tempfile::tempdir().unwrap();
    let index = Index::create(&path_in(&dir)).unwrap();
    let conn = index.connection();
    conn.execute(
        "INSERT INTO search (rowid, title, words) VALUES (?1, ?2, ?3)",
        (7, "Quad frames", "My new five inch build"),
    )
    .unwrap();
    let found: i64 = conn
        .query_row(
            "SELECT rowid FROM search WHERE search MATCH ?1",
            ["build"],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(found, 7);
}
