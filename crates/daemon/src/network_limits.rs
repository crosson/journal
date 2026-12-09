//! Limits on sessions and blocks, kept for this computer in `network`: one
//! `name = number` per line. A seed that grows busy can raise them.

use std::fs;
use std::io::Read;
use std::ops::RangeInclusive;

use journal_sync::limits::NetLimits;

use crate::error::DaemonError;
use crate::home::Home;

const FILE: &str = "network";
const TEMP_FILE: &str = "network.new";
const MAX_FILE_BYTES: u64 = 4096;

pub const SESSIONS: RangeInclusive<usize> = 16..=4096;
/// Also no more than `sessions`.
pub const SESSIONS_EACH: RangeInclusive<usize> = 4..=4096;
pub const REMEMBERED: RangeInclusive<usize> = 256..=1_000_000;

/// The saved limits. A missing or damaged file, or a bad line, means the
/// default, so sync always starts.
pub fn load(home: &Home) -> NetLimits {
    let mut limits = NetLimits::default();
    let Ok(file) = fs::File::open(home.dir().join(FILE)) else {
        return limits;
    };
    let mut text = String::new();
    let read = file.take(MAX_FILE_BYTES + 1).read_to_string(&mut text);
    if read.is_err() || text.len() as u64 > MAX_FILE_BYTES {
        return limits;
    }
    for line in text.lines() {
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let Some(number) = number(value.trim()) else {
            continue;
        };
        match name.trim() {
            "sessions" if SESSIONS.contains(&number) => limits.sessions = number,
            "sessions_each" if SESSIONS_EACH.contains(&number) => limits.sessions_each = number,
            "remembered" if REMEMBERED.contains(&number) => limits.remembered = number,
            _ => {}
        }
    }
    limits.sessions_each = limits.sessions_each.min(limits.sessions);
    limits
}

/// Check the limits, then save to a new file first and swap it in.
pub fn save(home: &Home, limits: &NetLimits) -> Result<(), DaemonError> {
    check(limits)?;
    let text = format!(
        "sessions = {}\nsessions_each = {}\nremembered = {}\n",
        limits.sessions, limits.sessions_each, limits.remembered
    );
    let temp = home.dir().join(TEMP_FILE);
    fs::write(&temp, text)?;
    fs::rename(&temp, home.dir().join(FILE))?;
    Ok(())
}

pub fn check(limits: &NetLimits) -> Result<(), DaemonError> {
    let fits = SESSIONS.contains(&limits.sessions)
        && SESSIONS_EACH.contains(&limits.sessions_each)
        && limits.sessions_each <= limits.sessions
        && REMEMBERED.contains(&limits.remembered);
    match fits {
        true => Ok(()),
        false => Err(DaemonError::BadNetLimits),
    }
}

/// Digits only: Rust's own parser also takes a leading `+`.
fn number(value: &str) -> Option<usize> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> (tempfile::TempDir, Home) {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::at(dir.path().to_path_buf());
        (dir, home)
    }

    #[test]
    fn no_file_means_the_defaults() {
        let (_dir, home) = home();
        assert_eq!(load(&home), NetLimits::default());
    }

    #[test]
    fn limits_are_saved_and_read_back() {
        let (_dir, home) = home();
        let limits = NetLimits {
            sessions: 1000,
            sessions_each: 200,
            remembered: 50_000,
        };
        save(&home, &limits).unwrap();
        assert_eq!(load(&home), limits);
    }

    #[test]
    fn bad_lines_keep_the_default() {
        let (dir, home) = home();
        let text = "sessions = +500\nsessions_each = 2\nremembered = 99999999\nhello\n";
        fs::write(dir.path().join(FILE), text).unwrap();
        assert_eq!(load(&home), NetLimits::default());
    }

    #[test]
    fn each_node_gets_no_more_than_all() {
        let (dir, home) = home();
        fs::write(dir.path().join(FILE), "sessions = 32\n").unwrap();
        assert_eq!(load(&home).sessions_each, 32);
        let limits = NetLimits {
            sessions: 32,
            sessions_each: 64,
            remembered: 4096,
        };
        assert!(save(&home, &limits).is_err());
    }

    #[test]
    fn a_huge_file_means_the_defaults() {
        let (dir, home) = home();
        let text = "sessions = 100\n".repeat(1000);
        fs::write(dir.path().join(FILE), text).unwrap();
        assert_eq!(load(&home), NetLimits::default());
    }
}
