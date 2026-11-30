//! The gateway's settings: a small file of `key = value` lines, then
//! environment variables, which win (SPEC §3).
//!
//! ```text
//! # Lines starting with # are skipped.
//! name = RC Hobby Forums
//! address = 127.0.0.1
//! port = 8080
//! path = /forum
//! data = /var/lib/journal
//! journals = 1f2e3d4c5b, 9a8b7c6d5e
//! ```

use std::fmt;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};

use journal_daemon::home::default_home;

const KEYS: [&str; 6] = ["name", "address", "port", "path", "data", "journals"];

/// How much of a journal's ID a setting must give.
const MIN_ID_DIGITS: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// The site's name, at the top of each page.
    pub name: String,
    pub address: IpAddr,
    pub port: u16,
    /// Empty, or like "/forum": no slash at the end.
    pub path: String,
    pub data: PathBuf,
    /// The start of each shown journal's ID, in hex. Others stay off the web.
    pub journals: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SettingsError {
    /// The file can't be read.
    NoFile(String),
    /// A line that isn't `key = value`.
    BadLine(usize),
    UnknownKey(String),
    /// A value that doesn't fit its key.
    BadValue(&'static str),
    NoDataFolder,
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettingsError::NoFile(file) => write!(f, "could not read {file}"),
            SettingsError::BadLine(line) => write!(f, "line {line} should look like: key = value"),
            SettingsError::UnknownKey(key) => write!(f, "there is no setting called '{key}'"),
            SettingsError::BadValue("journals") => write!(
                f,
                "each of 'journals' needs at least {MIN_ID_DIGITS} characters of its ID"
            ),
            SettingsError::BadValue(key) => write!(f, "the value of '{key}' doesn't work"),
            SettingsError::NoDataFolder => f.write_str("please set 'data' to your data folder"),
        }
    }
}

impl std::error::Error for SettingsError {}

impl Settings {
    /// Read the file, if any, then the variables `env` finds.
    pub fn load(
        file: Option<&Path>,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Settings, SettingsError> {
        let text = match file {
            None => String::new(),
            Some(path) => std::fs::read_to_string(path)
                .map_err(|_| SettingsError::NoFile(path.display().to_string()))?,
        };
        read(&text, env)
    }
}

fn read(text: &str, env: impl Fn(&str) -> Option<String>) -> Result<Settings, SettingsError> {
    let mut found = Found::default();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or(SettingsError::BadLine(number + 1))?;
        found.set(key.trim(), value.trim())?;
    }
    // Many hosts pick the port and say so in PORT.
    if let Some(port) = env("PORT") {
        found.set("port", port.trim())?;
    }
    for key in KEYS {
        if let Some(value) = env(&format!("JOURNAL_WEB_{}", key.to_uppercase())) {
            found.set(key, value.trim())?;
        }
    }
    found.finish()
}

#[derive(Default)]
struct Found {
    name: Option<String>,
    address: Option<IpAddr>,
    port: Option<u16>,
    path: String,
    data: Option<PathBuf>,
    journals: Vec<String>,
}

impl Found {
    fn set(&mut self, key: &str, value: &str) -> Result<(), SettingsError> {
        match key {
            "name" => self.name = Some(value.to_string()),
            "address" => self.address = Some(value.parse().map_err(|_| bad("address"))?),
            "port" => self.port = Some(value.parse().map_err(|_| bad("port"))?),
            "path" => self.path = clean_path(value)?,
            "data" => self.data = Some(PathBuf::from(value)),
            "journals" => self.journals = id_starts(value)?,
            other => return Err(SettingsError::UnknownKey(other.to_string())),
        }
        Ok(())
    }

    fn finish(self) -> Result<Settings, SettingsError> {
        let data = self
            .data
            .filter(|dir| !dir.as_os_str().is_empty())
            .or_else(|| default_home().map(|home| home.dir().to_path_buf()))
            .ok_or(SettingsError::NoDataFolder)?;
        Ok(Settings {
            name: self.name.unwrap_or_else(|| "Journals".to_string()),
            address: self.address.unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST)),
            port: self.port.unwrap_or(8080),
            path: self.path,
            data,
            journals: self.journals,
        })
    }
}

fn bad(key: &'static str) -> SettingsError {
    SettingsError::BadValue(key)
}

/// "/forum/" and "forum" become "/forum"; "/" becomes "". Only plain
/// characters, so it is safe in links and can't look like a route pattern.
fn clean_path(value: &str) -> Result<String, SettingsError> {
    let mut path = String::new();
    let trimmed = value.trim_matches('/');
    if trimmed.is_empty() {
        return Ok(path);
    }
    for part in trimmed.split('/') {
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        if part.is_empty() || !part.chars().all(plain) {
            return Err(bad("path"));
        }
        path.push('/');
        path.push_str(part);
    }
    Ok(path)
}

fn id_starts(value: &str) -> Result<Vec<String>, SettingsError> {
    let mut starts = Vec::new();
    for part in value.split(',') {
        let start = part.trim().to_lowercase();
        if start.is_empty() {
            continue;
        }
        if start.len() < MIN_ID_DIGITS || !start.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(bad("journals"));
        }
        starts.push(start);
    }
    Ok(starts)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn defaults_show_nothing_and_stay_on_this_computer() {
        let settings = read("data = /d", no_env).unwrap();
        assert_eq!(settings.address, IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_eq!((settings.port, settings.path.as_str()), (8080, ""));
        assert!(settings.journals.is_empty());
    }

    #[test]
    fn reads_every_key() {
        let text = "# mine\n\nname = A = B\naddress=0.0.0.0\nport = 99\npath = /forum/\n\
                    data = /d\njournals = 1F2E3D4C, 9a8b7c6d5e,\n";
        let settings = read(text, no_env).unwrap();
        assert_eq!(settings.name, "A = B");
        assert_eq!(settings.address, IpAddr::V4(Ipv4Addr::UNSPECIFIED));
        assert_eq!((settings.port, settings.path.as_str()), (99, "/forum"));
        assert_eq!(settings.data, PathBuf::from("/d"));
        assert_eq!(settings.journals, ["1f2e3d4c", "9a8b7c6d5e"]);
    }

    #[test]
    fn variables_win_over_the_file() {
        let env = |name: &str| match name {
            "PORT" => Some("81".to_string()),
            "JOURNAL_WEB_NAME" => Some("Env".to_string()),
            _ => None,
        };
        let settings = read("data = /d\nport = 80\nname = File", env).unwrap();
        assert_eq!((settings.port, settings.name.as_str()), (81, "Env"));

        let both = |name: &str| match name {
            "PORT" => Some("81".to_string()),
            "JOURNAL_WEB_PORT" => Some("82".to_string()),
            _ => None,
        };
        assert_eq!(read("data = /d", both).unwrap().port, 82);
    }

    #[test]
    fn says_what_is_wrong() {
        let why = |text: &str| read(text, no_env).unwrap_err();
        assert_eq!(why("# ok\nhello"), SettingsError::BadLine(2));
        assert_eq!(why("prot = 1"), SettingsError::UnknownKey("prot".into()));
        assert_eq!(why("port = 99999"), bad("port"));
        assert_eq!(why("address = here"), bad("address"));
        assert_eq!(why("journals = 1f2e"), bad("journals"));
        assert_eq!(why("journals = not-hex-digits"), bad("journals"));
        let missing = Settings::load(Some(Path::new("/no/such/file")), no_env);
        assert_eq!(missing, Err(SettingsError::NoFile("/no/such/file".into())));
    }

    #[test]
    fn paths_are_plain() {
        assert_eq!(clean_path("").unwrap(), "");
        assert_eq!(clean_path("/").unwrap(), "");
        assert_eq!(clean_path("a/b_c").unwrap(), "/a/b_c");
        for odd in ["/a//b", "/{x}", "/..", "/a b", "/\"", "//evil.com"] {
            assert_eq!(clean_path(odd), Err(bad("path")), "{odd}");
        }
    }
}
