//! Every row of the index as text, to compare two indexes.

use journal_store::Index;
use rusqlite::types::Value as SqlValue;

/// Search rows are listed by entry ID; their row numbers can differ.
const QUERIES: [(&str, &str); 6] = [
    ("topics", "SELECT * FROM topics ORDER BY 1"),
    ("posts", "SELECT * FROM posts ORDER BY 1"),
    ("comments", "SELECT * FROM comments ORDER BY 1"),
    ("members", "SELECT * FROM members ORDER BY 1"),
    ("mod_log", "SELECT * FROM mod_log ORDER BY 1"),
    (
        "search",
        "SELECT search_ids.id, title, words FROM search \
         JOIN search_ids ON search_ids.row = search.rowid ORDER BY 1",
    ),
];

pub fn dump(index: &Index) -> Vec<String> {
    let conn = index.connection();
    let mut out = Vec::new();
    for (table, sql) in QUERIES {
        let mut query = conn.prepare(sql).unwrap();
        let columns = query.column_count();
        let rows = query
            .query_map([], |row| {
                let values: Vec<SqlValue> = (0..columns).map(|i| row.get(i).unwrap()).collect();
                Ok(format!("{table}: {values:?}"))
            })
            .unwrap();
        out.extend(rows.map(|row| row.unwrap()));
    }
    let count = |sql: &str| -> i64 { conn.query_row(sql, [], |row| row.get(0)).unwrap() };
    let ids = count("SELECT count(*) FROM search_ids");
    let words = count("SELECT count(*) FROM search");
    out.push(format!("search rows: {ids} ids, {words} words"));
    out
}
