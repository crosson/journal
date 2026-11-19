// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::Path;

use common::{journal, person};
use journal_cli::read::clean;
use journal_cli::{CliError, run};

/// A forum with one post by Alice. Returns her home path and the post ID.
fn forum(dir: &tempfile::TempDir) -> (std::path::PathBuf, String) {
    let (path, _) = person(dir, "alice");
    journal(&path, &["journal", "create", "RC"]).unwrap();
    let printed = journal(
        &path,
        &[
            "post",
            "RC",
            "General",
            "Quad build",
            "--text",
            "Motors: 2207",
        ],
    )
    .unwrap();
    (path, id_in(&printed))
}

/// The ID a command printed, like "Posted 09355dccb73d".
fn id_in(printed: &str) -> String {
    printed
        .split_whitespace()
        .nth(1)
        .unwrap()
        .trim_matches(['(', ')'])
        .to_string()
}

/// Run a command with these bytes piped in.
fn journal_piped(home: &Path, words: &[&str], piped: &str) -> Result<String, CliError> {
    let mut typed = vec!["--home".to_string(), home.display().to_string()];
    typed.extend(words.iter().map(|w| w.to_string()));
    let mut out = Vec::new();
    run(&typed, &mut piped.as_bytes(), &mut out)?;
    Ok(String::from_utf8(out).unwrap())
}

#[test]
fn post_comment_list_and_show() {
    let dir = tempfile::tempdir().unwrap();
    let (path, post) = forum(&dir);
    journal(&path, &["comment", "RC", &post, "--text", "Nice!"]).unwrap();

    let listed = journal(&path, &["list", "RC", "General"]).unwrap();
    assert!(listed.contains("Quad build"));
    assert!(listed.contains("(1 comments, 0 stars)"));
    assert!(!listed.contains("Rules"), "Rules is in the Admin topic");

    let shown = journal(&path, &["show", "RC", &post]).unwrap();
    assert!(shown.contains("# Quad build"));
    assert!(shown.contains("Motors: 2207"));
    assert!(shown.contains("  Nice!"));
}

#[test]
fn words_can_be_piped_in() {
    let dir = tempfile::tempdir().unwrap();
    let (path, post) = forum(&dir);
    journal_piped(&path, &["comment", "RC", &post], "line one\nline two\n").unwrap();
    let shown = journal(&path, &["show", "RC", &post]).unwrap();
    assert!(shown.contains("  line one\n  line two\n"));
}

#[test]
fn pinned_posts_come_first() {
    let dir = tempfile::tempdir().unwrap();
    let (path, _) = forum(&dir);
    let listed = journal(&path, &["list", "RC"]).unwrap();
    let first = listed.lines().next().unwrap();
    assert!(first.contains("[pinned, locked] Rules"));
}

#[test]
fn edits_change_what_is_shown_and_searched() {
    let dir = tempfile::tempdir().unwrap();
    let (path, post) = forum(&dir);
    journal(
        &path,
        &[
            "edit",
            "RC",
            &post,
            "--title",
            "Quad build v2",
            "--text",
            "Motors: 2306",
        ],
    )
    .unwrap();
    let shown = journal(&path, &["show", "RC", &post]).unwrap();
    assert!(shown.contains("# Quad build v2") && shown.contains("Motors: 2306"));
    assert!(
        journal(&path, &["search", "RC", "2306"])
            .unwrap()
            .contains(&post)
    );
    assert!(
        journal(&path, &["search", "RC", "2207"])
            .unwrap()
            .contains("Nothing found")
    );
}

#[test]
fn deleted_comments_show_a_note_and_leave_search() {
    let dir = tempfile::tempdir().unwrap();
    let (path, post) = forum(&dir);
    let printed = journal(&path, &["comment", "RC", &post, "--text", "wrong thread"]).unwrap();
    let comment = id_in(&printed);
    assert!(
        journal(&path, &["search", "RC", "thread"])
            .unwrap()
            .contains(&comment)
    );

    journal(&path, &["delete", "RC", &comment]).unwrap();
    let shown = journal(&path, &["show", "RC", &post]).unwrap();
    assert!(shown.contains("[deleted by author]"));
    assert!(!shown.contains("wrong thread"));
    assert!(
        journal(&path, &["search", "RC", "thread"])
            .unwrap()
            .contains("Nothing found")
    );
}

#[test]
fn deleted_posts_drop_out_of_lists() {
    let dir = tempfile::tempdir().unwrap();
    let (path, post) = forum(&dir);
    journal(&path, &["delete", "RC", &post]).unwrap();
    assert!(!journal(&path, &["list", "RC"]).unwrap().contains(&post));
    let shown = journal(&path, &["show", "RC", &post]).unwrap();
    assert!(
        shown.contains("[deleted by author]"),
        "still opens by direct link"
    );
}

/// The line `list` prints for this post.
fn list_line(path: &Path, post: &str) -> String {
    let listed = journal(path, &["list", "RC"]).unwrap();
    listed
        .lines()
        .find(|l| l.starts_with(post))
        .unwrap()
        .to_string()
}

#[test]
fn stars_count_and_can_be_taken_back() {
    let dir = tempfile::tempdir().unwrap();
    let (path, post) = forum(&dir);
    journal(&path, &["star", "RC", &post]).unwrap();
    assert!(list_line(&path, &post).ends_with("1 stars)"));
    journal(&path, &["unstar", "RC", &post]).unwrap();
    assert!(list_line(&path, &post).ends_with("0 stars)"));
}

#[test]
fn comments_need_a_real_post() {
    let dir = tempfile::tempdir().unwrap();
    let (path, _) = forum(&dir);
    assert!(matches!(
        journal(&path, &["comment", "RC", "abcdef", "--text", "hi"]),
        Err(CliError::NotFound(_))
    ));
    assert!(matches!(
        journal(&path, &["post", "RC", "Nope", "Title", "--text", "hi"]),
        Err(CliError::NotFound(_))
    ));
}

#[test]
fn the_journal_refuses_bad_words() {
    let dir = tempfile::tempdir().unwrap();
    let (path, post) = forum(&dir);
    let escape = "red \u{1b}[31m text";
    assert!(journal(&path, &["comment", "RC", &post, "--text", escape]).is_err());
    let two_line_title = "two\nlines";
    assert!(
        journal(
            &path,
            &["post", "RC", "General", two_line_title, "--text", "x"]
        )
        .is_err()
    );
}

#[test]
fn printed_words_never_carry_control_characters() {
    assert_eq!(clean("red \u{1b}[31m text\u{7}"), "red [31m text");
    assert_eq!(clean("tab\tand\nnewline"), "tab\tand\nnewline");
}
