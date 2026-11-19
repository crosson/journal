#![allow(dead_code)]

use std::path::{Path, PathBuf};

use journal_cli::home::Home;
use journal_cli::{CliError, run};

/// Run a command with this home; return what it printed.
pub fn journal(home: &Path, words: &[&str]) -> Result<String, CliError> {
    let mut typed = vec!["--home".to_string(), home.display().to_string()];
    typed.extend(words.iter().map(|w| w.to_string()));
    let mut out = Vec::new();
    run(&typed, &mut std::io::empty(), &mut out)?;
    Ok(String::from_utf8(out).unwrap())
}

/// A set-up home called `name` inside `dir`.
pub fn person(dir: &tempfile::TempDir, name: &str) -> (PathBuf, Home) {
    let path = dir.path().join(name);
    journal(&path, &["init"]).unwrap();
    let home = Home::find(Some(path.clone())).unwrap();
    (path, home)
}
