//! Pairing a browser (SPEC §4.4): a `web` cert for one journal, 30 days.
//! The site's name stays on this machine, in `paired_sites.json`.

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Read};

use journal_core::display::{Sigil, proquint_name, sigil};
use journal_core::identity::{Action, DeviceCert, DeviceKind, IdentityFacts, JournalScope};
use journal_core::{Id, PublicKey, Seed};
use serde::Serialize;

use crate::devices::{add_to_log, read_log};
use crate::error::DaemonError;
use crate::hex::to_hex;
use crate::home::Home;
use crate::journals;
use crate::json;
use crate::me::MyIdentity;
use crate::pair_code::{PairCode, key_id, read_pair_code};

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
pub const WEB_CERT_MS: u64 = 30 * DAY_MS;

const SITES_FILE: &str = "paired_sites.json";
const SITES_TEMP_FILE: &str = "paired_sites.json.new";
const MAX_SITES_BYTES: u64 = 1024 * 1024;

/// What a browser may do: everything but moderate (SPEC §4.4).
pub const WEB_ACTIONS: [Action; 6] = [
    Action::Post,
    Action::Comment,
    Action::Star,
    Action::Edit,
    Action::Delete,
    Action::Invite,
];

/// What the app shows before you say yes.
#[derive(Debug, Clone, Serialize)]
pub struct PairPreview {
    #[serde(serialize_with = "json::id")]
    pub journal: Id,
    /// Your own name for the journal.
    pub journal_name: String,
    /// As the code claims it.
    pub site: String,
    /// The key's name, like "lusab-dorif", to check against the browser.
    pub key_name: String,
    #[serde(serialize_with = "json::sigil")]
    pub key_sigil: Sigil,
}

/// Read a code and check it could be paired, without signing anything.
pub fn preview(home: &Home, code: &str) -> Result<PairPreview, DaemonError> {
    let (code, _) = check(home, code)?;
    let id = key_id(&code.key);
    Ok(PairPreview {
        journal: code.journal,
        journal_name: journal_name(home, &code.journal)?,
        site: code.site,
        key_name: proquint_name(&id),
        key_sigil: sigil(&id),
    })
}

/// Sign a `web` cert for the code's key. Returns the cert's entry ID.
pub fn pair(home: &Home, seed: &Seed, code: &str, now: u64) -> Result<Id, DaemonError> {
    let (code, me) = check(home, code)?;
    let cert = DeviceCert {
        device_pub: code.key,
        kind: DeviceKind::Web,
        label: next_web_label(home, &me)?,
        journals: JournalScope::Only(vec![code.journal]),
        actions: WEB_ACTIONS.to_vec(),
        expires: now.saturating_add(WEB_CERT_MS),
    };
    let id = add_to_log(home, seed, &me, &IdentityFacts::DeviceCert(cert))?;
    remember_site(home, &code.key, &code.site)?;
    Ok(id)
}

/// The site name a paired key's code claimed, if this machine paired it.
pub fn site_of(home: &Home, key: &PublicKey) -> Result<Option<String>, DaemonError> {
    Ok(load_sites(home)?.remove(&to_hex(key.as_bytes())))
}

/// The code reads, you are in its journal, and the key is new to you.
fn check(home: &Home, code: &str) -> Result<(PairCode, MyIdentity), DaemonError> {
    let code = read_pair_code(code)?;
    if !journals::list(home)?.iter().any(|j| j.id == code.journal) {
        return Err(DaemonError::BadPairCode("you aren't in that journal"));
    }
    let me = journals::me_in(home, &code.journal)?;
    let (_, state) = read_log(home, &me)?;
    if state.certs.iter().any(|r| r.cert.device_pub == code.key) {
        return Err(DaemonError::BadPairCode(
            "that key is already one of your devices",
        ));
    }
    Ok((code, me))
}

fn journal_name(home: &Home, journal: &Id) -> Result<String, DaemonError> {
    let found = journals::list(home)?.into_iter().find(|j| j.id == *journal);
    Ok(found.map(|j| j.name).unwrap_or_default())
}

/// "web 1", "web 2", and so on: one more than the browsers paired before.
fn next_web_label(home: &Home, me: &MyIdentity) -> Result<String, DaemonError> {
    let (_, state) = read_log(home, me)?;
    let mut keys: Vec<PublicKey> = Vec::new();
    for record in &state.certs {
        if record.cert.kind == DeviceKind::Web && !keys.contains(&record.cert.device_pub) {
            keys.push(record.cert.device_pub);
        }
    }
    Ok(format!("web {}", keys.len() + 1))
}

fn remember_site(home: &Home, key: &PublicKey, site: &str) -> Result<(), DaemonError> {
    let mut sites = load_sites(home)?;
    sites.insert(to_hex(key.as_bytes()), site.to_string());
    let text = serde_json::to_string(&sites).map_err(|_| DaemonError::BadSettings)?;
    let temp = home.dir().join(SITES_TEMP_FILE);
    fs::write(&temp, text)?;
    fs::rename(&temp, home.dir().join(SITES_FILE))?;
    Ok(())
}

/// Key as hex -> site name. A missing, damaged, or huge file means none.
fn load_sites(home: &Home) -> Result<BTreeMap<String, String>, DaemonError> {
    let file = match fs::File::open(home.dir().join(SITES_FILE)) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(error.into()),
    };
    let mut text = String::new();
    let read = file.take(MAX_SITES_BYTES + 1).read_to_string(&mut text);
    if read.is_err() || text.len() as u64 > MAX_SITES_BYTES {
        return Ok(BTreeMap::new());
    }
    Ok(serde_json::from_str(&text).unwrap_or_default())
}
