// Test helpers may panic; that is how a test fails.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! HOSTING.md's settings are real, and its usual values are the true ones.

use journal_web::settings::Settings;

const GUIDE: &str = include_str!("../../../HOSTING.md");

/// The n-th block of this kind, like "```ini".
fn block(kind: &str, n: usize) -> &'static str {
    let start = format!("```{kind}\n");
    let after = GUIDE.split(&start).nth(n + 1).expect("the block");
    after.split("```").next().unwrap()
}

fn load(text: &str) -> Settings {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("web.conf");
    std::fs::write(&path, text).unwrap();
    Settings::load(Some(&path), |_| None).unwrap()
}

#[test]
fn the_first_settings_work() {
    let link = format!("jrnl:01{}?peer={}", "ab".repeat(32), "cd".repeat(32));
    let settings = load(&block("ini", 0).replace("<LINK>", &link));
    assert_eq!(settings.name, "RC Forums");
    assert_eq!(settings.journals.len(), 1);
}

#[test]
fn the_usual_values_are_the_true_ones() {
    let data = "data = /home/you/.journal-web\n";
    let guide = load(block("ini", 1));
    assert!(block("ini", 1).contains(data));
    assert_eq!(guide, load(data));
}

#[test]
fn the_colors_are_ones_the_pages_use() {
    let pages = include_str!("../src/style.css");
    let mut seen = 0;
    for line in block("css", 0).lines() {
        if let Some((name, _)) = line.trim().split_once(':')
            && name.starts_with("--")
        {
            assert!(pages.contains(&format!("var({name})")), "{name}");
            seen += 1;
        }
    }
    assert_eq!(seen, 5);
}
