// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Every write in the app goes through `write_in` in writes.rs, which
//! announces the new entries (SPEC §14.4). Checked by reading the source.

use std::fs;
use std::path::PathBuf;

/// Every file in src/, as (name, text).
fn src_files() -> Vec<(String, String)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    for item in fs::read_dir(dir).unwrap() {
        let path = item.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        found.push((name, fs::read_to_string(&path).unwrap()));
    }
    assert!(found.iter().any(|(name, _)| name == "writes.rs"));
    found
}

/// Ways to get something that signs entries in a journal.
const WRITER_MAKERS: [&str; 4] = ["writer_for(", "Writer::new(", "Writer {", ".writer()"];

#[test]
fn only_writes_rs_makes_a_writer() {
    for (name, text) in src_files() {
        if name == "writes.rs" {
            continue;
        }
        for maker in WRITER_MAKERS {
            assert!(
                !text.contains(maker),
                "{name} uses {maker}; write through writes::write_in so it is announced"
            );
        }
    }
}

#[test]
fn the_one_writer_in_writes_rs_announces() {
    let text = src_files()
        .into_iter()
        .find(|(name, _)| name == "writes.rs")
        .unwrap()
        .1;
    for maker in WRITER_MAKERS {
        let uses = text.matches(maker).count();
        let allowed = usize::from(maker == "writer_for(");
        assert_eq!(uses, allowed, "{maker} in writes.rs");
    }
    let helper = text.split("fn write_in").nth(1).unwrap();
    let helper = helper.split("\nfn ").next().unwrap();
    assert!(helper.contains("writer_for("), "write_in makes the writer");
    assert!(helper.contains("announce("), "write_in announces");
}
