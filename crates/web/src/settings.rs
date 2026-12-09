//! The gateway's settings: a small file of `key = value` lines, then
//! environment variables, which win (SPEC §3).
//!
//! ```text
//! # Lines starting with # are skipped.
//! name = RC Hobby Forums
//! address = 127.0.0.1
//! port = 8080
//! path = /forum
//! data = /var/lib/journal-web
//! journals = jrnl:01ab…?peer=cd…
//! journals = jrnl:01ef…?peer=cd…
//! connections = 256
//! connections_each = 64
//! css = /etc/journal-web/site.css
//! header = /etc/journal-web/header.html
//! footer = /etc/journal-web/footer.html
//! ad_top = /etc/journal-web/ad-top.html
//! ad_side = /etc/journal-web/ad-side.html
//! ad_bottom = /etc/journal-web/ad-bottom.html
//! writing = paired
//! public = https://forum.example.com
//! ```

use std::fmt;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};

use journal_daemon::home::default_home;
use journal_daemon::links::{Link, read_link};

use crate::limits::Limits;
use crate::look::LookFiles;

const KEYS: [&str; 16] = [
    "name",
    "address",
    "port",
    "path",
    "data",
    "journals",
    "connections",
    "connections_each",
    "css",
    "header",
    "footer",
    "ad_top",
    "ad_side",
    "ad_bottom",
    "writing",
    "public",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// The site's name, at the top of each page.
    pub name: String,
    pub address: IpAddr,
    pub port: u16,
    /// Empty, or like "/forum": no slash at the end.
    pub path: String,
    pub data: PathBuf,
    /// The public journals to follow and show. Others stay off the web.
    pub journals: Vec<Link>,
    /// Connections at once, from everyone.
    pub connections: usize,
    /// Connections at once from one address; 0 means no cap. This computer
    /// isn't counted. Use 0 behind a proxy on another one.
    pub connections_each: usize,
    pub look: LookFiles,
    pub writing: Writing,
    /// Like "https://forum.example.com": no slash at the end. May be empty
    /// while writing is off.
    pub public: String,
}

/// Who may write through this site (SPEC §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Writing {
    Off,
    /// People who pair a browser with their app.
    Paired,
    /// Newcomers may also sign up here.
    Anyone,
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
    /// Never prints the link: it may hold a secret.
    BadLink,
    InviteInLink,
    NoDataFolder,
    /// Writing needs `public` to start with https://.
    WritingNeedsHttps,
    /// Writing needs a site of its own, not a path.
    WritingUnderPath,
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettingsError::NoFile(file) => write!(f, "could not read {file}"),
            SettingsError::BadLine(line) => write!(f, "line {line} should look like: key = value"),
            SettingsError::UnknownKey(key) => write!(f, "there is no setting called '{key}'"),
            SettingsError::BadLink => f.write_str("each of 'journals' must be a journal link"),
            SettingsError::InviteInLink => f.write_str(
                "a link in 'journals' has an invite; remove its 'invite=' part to keep it secret",
            ),
            SettingsError::BadValue(key) => write!(f, "the value of '{key}' doesn't work"),
            SettingsError::NoDataFolder => f.write_str("please set 'data' to your data folder"),
            SettingsError::WritingNeedsHttps => f.write_str(
                "writing needs 'public' set to this site's https:// address, like https://forum.example.com (or http://localhost:PORT, to try it on this computer)",
            ),
            SettingsError::WritingUnderPath => f.write_str(
                "writing needs a site of its own: it can't be on when 'path' is set",
            ),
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
        Settings::from_text(&text, env)
    }

    /// Read settings from text already in hand, then the variables.
    pub fn from_text(
        text: &str,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Settings, SettingsError> {
        read(text, env)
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
            // Journals add up in the file; a variable replaces them.
            if key == "journals" {
                found.journals.clear();
            }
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
    journals: Vec<Link>,
    connections: Option<usize>,
    connections_each: Option<usize>,
    look: LookFiles,
    writing: Option<Writing>,
    public: String,
}

impl Found {
    fn set(&mut self, key: &str, value: &str) -> Result<(), SettingsError> {
        match key {
            "name" => self.name = Some(value.to_string()),
            "address" => self.address = Some(value.parse().map_err(|_| bad("address"))?),
            "port" => self.port = Some(port(value)?),
            "path" => self.path = clean_path(value)?,
            "data" => self.data = Some(PathBuf::from(value)),
            "journals" => self.journals.extend(links(value)?),
            "connections" => self.connections = Some(whole_number(value, "connections", 1)?),
            "connections_each" => {
                self.connections_each = Some(whole_number(value, "connections_each", 0)?);
            }
            "css" => self.look.css = file(value),
            "header" => self.look.header = file(value),
            "footer" => self.look.footer = file(value),
            "ad_top" => self.look.ad_top = file(value),
            "ad_side" => self.look.ad_side = file(value),
            "ad_bottom" => self.look.ad_bottom = file(value),
            "writing" => self.writing = Some(writing(value)?),
            "public" => self.public = public(value)?,
            other => return Err(SettingsError::UnknownKey(other.to_string())),
        }
        Ok(())
    }

    fn finish(self) -> Result<Settings, SettingsError> {
        let data = self
            .data
            .filter(|dir| !dir.as_os_str().is_empty())
            .or_else(default_data)
            .ok_or(SettingsError::NoDataFolder)?;
        let limits = Limits::default();
        let writing = self.writing.unwrap_or(Writing::Off);
        if writing != Writing::Off {
            if !is_secure(&self.public) {
                return Err(SettingsError::WritingNeedsHttps);
            }
            if !self.path.is_empty() {
                return Err(SettingsError::WritingUnderPath);
            }
        }
        Ok(Settings {
            name: self.name.unwrap_or_else(|| "Journals".to_string()),
            address: self.address.unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST)),
            port: self.port.unwrap_or(8080),
            path: self.path,
            data,
            journals: self.journals,
            connections: self.connections.unwrap_or(limits.total),
            connections_each: self.connections_each.unwrap_or(limits.each),
            look: self.look,
            writing,
            public: self.public,
        })
    }
}

/// `~/.journal-web`: never `~/.journal`, which may hold your seed.
fn default_data() -> Option<PathBuf> {
    default_home().map(|home| home.dir().with_file_name(".journal-web"))
}

fn bad(key: &'static str) -> SettingsError {
    SettingsError::BadValue(key)
}

/// An empty value means no file.
fn file(value: &str) -> Option<PathBuf> {
    match value {
        "" => None,
        path => Some(PathBuf::from(path)),
    }
}

/// Digits only: Rust's own parser also takes a leading `+`.
fn digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

fn port(value: &str) -> Result<u16, SettingsError> {
    match value.parse() {
        Ok(port) if digits(value) => Ok(port),
        _ => Err(bad("port")),
    }
}

/// A number from `least` to 100,000.
fn whole_number(value: &str, key: &'static str, least: usize) -> Result<usize, SettingsError> {
    match value.parse() {
        Ok(_) if !digits(value) => Err(bad(key)),
        Ok(number) if (least..=100_000).contains(&number) => Ok(number),
        _ => Err(bad(key)),
    }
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

fn writing(value: &str) -> Result<Writing, SettingsError> {
    match value {
        "off" => Ok(Writing::Off),
        "paired" => Ok(Writing::Paired),
        "anyone" => Ok(Writing::Anyone),
        _ => Err(bad("writing")),
    }
}

/// HTTPS, or this computer: browsers count it as secure, so writing can
/// be tried without a certificate.
fn is_secure(public: &str) -> bool {
    if public.starts_with("https://") {
        return true;
    }
    let Some(host) = public.strip_prefix("http://") else {
        return false;
    };
    ["localhost", "127.0.0.1", "[::1]"].iter().any(|own| {
        host.strip_prefix(own)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
    })
}

/// `http(s)://host[:port]`, nothing after. A slash at the end is dropped.
fn public(value: &str) -> Result<String, SettingsError> {
    let value = value.strip_suffix('/').unwrap_or(value);
    if value.is_empty() {
        return Ok(String::new());
    }
    let host = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
        .ok_or(bad("public"))?;
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']');
    if host.is_empty() || !host.chars().all(plain) {
        return Err(bad("public"));
    }
    Ok(value.to_ascii_lowercase())
}

/// Links, with commas between them.
fn links(value: &str) -> Result<Vec<Link>, SettingsError> {
    let mut found = Vec::new();
    for part in value.split(',') {
        if part.trim().is_empty() {
            continue;
        }
        let link = read_link(part).map_err(|_| SettingsError::BadLink)?;
        if link.secret.is_some() {
            return Err(SettingsError::InviteInLink);
        }
        found.push(link);
    }
    Ok(found)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use journal_core::Id;
    use journal_daemon::hex::id_to_hex;

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn defaults_show_nothing_and_stay_on_this_computer() {
        let settings = read("data = /d", no_env).unwrap();
        assert_eq!(settings.address, IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_eq!((settings.port, settings.path.as_str()), (8080, ""));
        assert!(settings.journals.is_empty());
        let limits = (settings.connections, settings.connections_each);
        assert_eq!(limits, (256, 64));
        assert_eq!(
            (settings.writing, settings.public.as_str()),
            (Writing::Off, "")
        );
    }

    #[test]
    fn writing_needs_https_and_a_site_of_its_own() {
        let why = |text: &str| read(text, no_env).unwrap_err();
        assert_eq!(why("writing = paired"), SettingsError::WritingNeedsHttps);
        let http = "writing = paired\npublic = http://forum.example.com";
        assert_eq!(why(http), SettingsError::WritingNeedsHttps);
        let under = "writing = paired\npublic = https://example.com\npath = /forum";
        assert_eq!(why(under), SettingsError::WritingUnderPath);
        assert_eq!(why("writing = yes"), bad("writing"));

        let good = "data = /d\nwriting = paired\npublic = https://Forum.Example.com:8443/";
        let settings = read(good, no_env).unwrap();
        assert_eq!(settings.writing, Writing::Paired);
        assert_eq!(settings.public, "https://forum.example.com:8443");
        let anyone = good.replace("paired", "anyone");
        assert_eq!(read(&anyone, no_env).unwrap().writing, Writing::Anyone);
        let off = read("data = /d\npath = /forum\npublic = http://x.org", no_env).unwrap();
        assert_eq!(off.writing, Writing::Off);
    }

    #[test]
    fn writing_may_be_tried_on_this_computer_without_https() {
        for own in [
            "http://localhost",
            "http://localhost:8095",
            "http://127.0.0.1:8095",
            "http://[::1]:8095",
        ] {
            let text = format!("data = /d\nwriting = paired\npublic = {own}");
            assert!(read(&text, no_env).is_ok(), "{own}");
        }
        for other in [
            "http://localhost.example.com",
            "http://127.0.0.1.example.com",
            "http://10.0.0.1",
            "http://example.com/localhost",
        ] {
            let text = format!("data = /d\nwriting = paired\npublic = {other}");
            assert!(read(&text, no_env).is_err(), "{other}");
        }
        let off = read("data = /d\npublic = http://x.org", no_env).unwrap();
        assert_eq!(off.writing, Writing::Off);
    }

    #[test]
    fn the_public_address_is_only_a_scheme_and_a_host() {
        for odd in [
            "forum.example.com",
            "https://",
            "https://a.org/forum",
            "https://a.org?x",
            "https://user@a.org",
            "https://a b.org",
            "javascript:alert(1)",
        ] {
            assert_eq!(public(odd), Err(bad("public")), "{odd}");
        }
        assert_eq!(public("https://[::1]:8443").unwrap(), "https://[::1]:8443");
    }

    #[test]
    fn reads_every_key() {
        let text = "# mine\n\nname = A = B\naddress=0.0.0.0\nport = 99\npath = /forum/\n\
                    data = /d\nconnections = 9\nconnections_each = 0\n\
                    css = /a.css\nheader = /h.html\nfooter =\n\
                    ad_top = /t.html\nad_side =\nad_bottom = /b.html\n";
        let settings = read(text, no_env).unwrap();
        assert_eq!(settings.name, "A = B");
        assert_eq!(settings.address, IpAddr::V4(Ipv4Addr::UNSPECIFIED));
        assert_eq!((settings.port, settings.path.as_str()), (99, "/forum"));
        assert_eq!(settings.data, PathBuf::from("/d"));
        let limits = (settings.connections, settings.connections_each);
        assert_eq!(limits, (9, 0));
        let look = LookFiles {
            css: Some(PathBuf::from("/a.css")),
            header: Some(PathBuf::from("/h.html")),
            footer: None,
            ad_top: Some(PathBuf::from("/t.html")),
            ad_side: None,
            ad_bottom: Some(PathBuf::from("/b.html")),
        };
        assert_eq!(settings.look, look);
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
        assert_eq!(why("connections = 0"), bad("connections"));
        assert_eq!(why("connections_each = -1"), bad("connections_each"));
        assert_eq!(why("address = here"), bad("address"));
        assert_eq!(why("journals = RC Club"), SettingsError::BadLink);
        let missing = Settings::load(Some(Path::new("/no/such/file")), no_env);
        assert_eq!(missing, Err(SettingsError::NoFile("/no/such/file".into())));
    }

    fn link(n: u8) -> String {
        let id = id_to_hex(&Id::hash_of(&[n]));
        format!("jrnl:{id}?peer={}", "0a".repeat(32))
    }

    #[test]
    fn journals_add_up_and_a_variable_replaces_them() {
        let ids = |settings: &Settings| -> Vec<Id> {
            settings.journals.iter().map(|l| l.journal).collect()
        };
        let text = format!(
            "data = /d\njournals = {}, {},\njournals = {}",
            link(1),
            link(2),
            link(3)
        );
        let expected = [1, 2, 3].map(|n| Id::hash_of(&[n]));
        assert_eq!(ids(&read(&text, no_env).unwrap()), expected);

        let env = |name: &str| (name == "JOURNAL_WEB_JOURNALS").then(|| link(4));
        assert_eq!(ids(&read(&text, env).unwrap()), [Id::hash_of(&[4])]);
    }

    #[test]
    fn an_invite_secret_is_refused_and_never_printed() {
        let secret = "5e".repeat(32);
        for line in [
            format!("journals = {}&invite={secret}", link(1)),
            format!("journals = {}&peer=oops&invite={secret}", link(1)),
        ] {
            let error = read(&line, no_env).unwrap_err();
            assert!(!error.to_string().contains(&secret), "{error}");
            assert!(!format!("{error:?}").contains(&secret));
        }
        let line = format!("journals = {}&invite={secret}", link(1));
        assert_eq!(read(&line, no_env), Err(SettingsError::InviteInLink));
    }

    #[test]
    fn the_usual_data_folder_is_not_the_one_with_your_seed() {
        if let Some(home) = default_home() {
            let settings = read("", no_env).unwrap();
            assert_ne!(settings.data, home.dir());
            assert!(settings.data.ends_with(".journal-web"));
        }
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
