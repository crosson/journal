//! Mod and admin actions (SPEC §6.2). Core decides who may do what; these
//! only sign the entries.

use std::io::Write;

use journal_core::Id;
use journal_core::cbor::Value;
use journal_core::display::proquint_name;
use journal_core::journal::{JournalFacts, ReasonCode, Role};
use journal_core::registry::mod_words_key;

use crate::content::find_entry;
use crate::error::CliError;
use crate::read::utc_time;
use journal_daemon::hex::{digest_hex, short};
use journal_daemon::journals::OpenJournal;
use journal_daemon::write::write_entry;

/// Let a held post or comment show, or graduate a member at once (§6.4).
pub fn approve(open: &mut OpenJournal, which: &str) -> Result<Id, CliError> {
    let target = match find_entry(open, which) {
        Ok(entry) => entry,
        Err(CliError::NotFound(_)) => find_member(open, which)?,
        Err(error) => return Err(error),
    };
    Ok(write_entry(
        open,
        &JournalFacts::ModApprove { target },
        None,
    )?)
}

pub fn hide(
    open: &mut OpenJournal,
    which: &str,
    reason: Option<&str>,
    note: Option<&str>,
) -> Result<Id, CliError> {
    let target = find_entry(open, which)?;
    let reason = Some(needed_reason(reason)?);
    let facts = JournalFacts::ModHide {
        target,
        hidden: true,
        reason,
    };
    Ok(write_entry(open, &facts, note_words(note))?)
}

pub fn unhide(open: &mut OpenJournal, which: &str) -> Result<Id, CliError> {
    let target = find_entry(open, which)?;
    let facts = JournalFacts::ModHide {
        target,
        hidden: false,
        reason: None,
    };
    Ok(write_entry(open, &facts, None)?)
}

pub fn prune(
    open: &mut OpenJournal,
    which: &str,
    reason: Option<&str>,
    note: Option<&str>,
) -> Result<Id, CliError> {
    let target = find_entry(open, which)?;
    let reason = needed_reason(reason)?;
    Ok(write_entry(
        open,
        &JournalFacts::ModPrune { target, reason },
        note_words(note),
    )?)
}

/// Pin at `position` (1 is first), or unpin with None.
pub fn pin(
    open: &mut OpenJournal,
    which: &str,
    position: Option<u16>,
    reason: Option<&str>,
) -> Result<Id, CliError> {
    let post = find_entry(open, which)?;
    let reason = match position {
        Some(_) => Some(needed_reason(reason)?),
        None => None,
    };
    let facts = JournalFacts::ModPin {
        post,
        position,
        reason,
    };
    Ok(write_entry(open, &facts, None)?)
}

pub fn lock(
    open: &mut OpenJournal,
    which: &str,
    locked: bool,
    reason: Option<&str>,
) -> Result<Id, CliError> {
    let post = find_entry(open, which)?;
    let reason = if locked {
        Some(needed_reason(reason)?)
    } else {
        None
    };
    let facts = JournalFacts::ModLock {
        post,
        locked,
        reason,
    };
    Ok(write_entry(open, &facts, None)?)
}

/// One admin makes a member a mod. Admin changes need a quorum (§6.9),
/// which the CLI does not offer.
pub fn grant_mod(open: &mut OpenJournal, who: &str) -> Result<Id, CliError> {
    let target = find_member(open, who)?;
    let facts = JournalFacts::RoleGrant {
        target,
        role: Role::Mod,
        quorum: None,
    };
    Ok(write_entry(open, &facts, None)?)
}

pub fn members(open: &OpenJournal, out: &mut impl Write) -> Result<(), CliError> {
    for member in open.store.view().members {
        let role = member.role.map_or("member", |r| r.name());
        let probation = if member.probation {
            ", on probation"
        } else {
            ""
        };
        let you = if member.identity == open.me.id {
            "  (you)"
        } else {
            ""
        };
        writeln!(
            out,
            "{}  ~{}  {role}{probation}{you}",
            short(&member.identity),
            proquint_name(&member.identity)
        )?;
    }
    Ok(())
}

/// Every mod and admin action, oldest first. Anyone can read this (§6.3).
pub fn mod_log(open: &OpenJournal, out: &mut impl Write) -> Result<(), CliError> {
    let mut log = open.store.view().mod_log;
    log.sort_by(|a, b| a.time.cmp(&b.time).then(a.id.cmp(&b.id)));
    if log.is_empty() {
        writeln!(out, "No mod actions yet.")?;
    }
    for action in log {
        let target = action.target.map(|t| short(&t)).unwrap_or_default();
        let reason = action.reason.map_or("", |r| r.name());
        writeln!(
            out,
            "{}  ~{}  {}  {target}  {reason}",
            utc_time(action.time),
            proquint_name(&action.who),
            action.action
        )?;
    }
    Ok(())
}

/// A member by `~name` or the start of their ID (4+ hex digits).
pub fn find_member(open: &OpenJournal, which: &str) -> Result<Id, CliError> {
    let found: Vec<Id> = open
        .store
        .view()
        .members
        .iter()
        .map(|m| m.identity)
        .filter(|id| match which.strip_prefix('~') {
            Some(name) => proquint_name(id) == name,
            None => which.len() >= 4 && digest_hex(id).starts_with(which),
        })
        .collect();
    match found.as_slice() {
        [one] => Ok(*one),
        [] => Err(CliError::NotFound(which.to_string())),
        _ => Err(CliError::TooManyMatches(which.to_string())),
    }
}

/// Hide, prune, pin, and lock need a reason (§6.2).
fn needed_reason(reason: Option<&str>) -> Result<ReasonCode, CliError> {
    let usage = || CliError::Usage("give --reason spam, off_topic, rules, or other".to_string());
    let name = reason.ok_or_else(usage)?;
    ReasonCode::from_name(name).map_err(|_| usage())
}

fn note_words(note: Option<&str>) -> Option<Value> {
    note.map(|text| {
        Value::Map(vec![(
            Value::Uint(mod_words_key::NOTE),
            Value::Text(text.to_string()),
        )])
    })
}
